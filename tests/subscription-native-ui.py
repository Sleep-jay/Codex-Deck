"""Real Windows desktop/WebView2 regression. Only isolated synthetic login snapshots and accounts."""
from pathlib import Path
from datetime import datetime, timezone, timedelta
from urllib.request import urlopen
from base64 import urlsafe_b64encode
import json, os, re, socket, subprocess, tempfile, time
from playwright.sync_api import sync_playwright, expect

exe = Path(os.environ["DECK_TEST_EXE"]).resolve(strict=True)
assert "subscription-fix" in exe.name.lower(), "Must use a separately staged test candidate"
root = Path(tempfile.mkdtemp(prefix="codex-deck-subscription-qa-")).resolve()
(root/".codex-deck-fixture").write_text("Synthetic test data; live requests forbidden.",encoding="utf8")
now = datetime.now(timezone.utc)
ms = int(now.timestamp()*1000)
iat = int(now.timestamp())-2
old_iat = iat-86400*5
old_deadline=(now-timedelta(hours=4)).isoformat()
new_deadline=(now+timedelta(days=27,hours=4)).isoformat()
fresh = lambda plan: {"status":"confirmed","planType":plan,"checkedAt":str(ms),"lastConfirmedAt":str(ms)}
accounts=[]
for id, name, plan, observation in [
    ("current","新登录记录","plus",fresh("plus")),
    ("renewed","续费后旧账期","plus",fresh("plus")),
    ("downgrade","已转免费","plus",fresh("free")),
    ("cached","网络失败缓存","plus",{"status":"unavailable","planType":"plus","checkedAt":str(ms),"lastConfirmedAt":str(ms-3600000)}),
]:
    account_id="fixture-subscription-"+id
    info={"email":f"{id}@example.invalid","accountId":"workspace-"+id,
          "userId":"fixture-user-"+id,"planType":plan,
          "subscriptionActiveUntil":old_deadline,"subscriptionRecordedAt":old_iat*1000,
          "subscriptionReferencePlanType":plan}
    accounts.append({"id":account_id,"alias":name,"isActive":id=="current","accountInfo":info,
        "usageInfo":{"status":"ok","lastUpdated":str(ms),"subscription":observation,"fiveHourLimit":{"percentLeft":0,"resetTime":""},"weeklyLimit":{"percentLeft":50,"resetTime":""}},
        "createdAt":now.isoformat(),"updatedAt":now.isoformat()})
    if id in ("current","renewed"):
        # Exactly the same fresh fake ID token in the saved account and current-login fixture:
        # startup sync must still advance the stored reference from the previous period.
        claims={"iat":iat if id=="current" else old_iat,"email":info["email"],"https://api.openai.com/auth":{
            "chatgpt_account_id":info["accountId"],"chatgpt_user_id":info["userId"],
            "chatgpt_plan_type":"plus","chatgpt_subscription_active_until":new_deadline if id=="current" else old_deadline}}
        encoded=urlsafe_b64encode(json.dumps(claims).encode()).decode().rstrip("=")
        auth={"OPENAI_API_KEY":None,"tokens":{"id_token":"fixture."+encoded+".fixture",
            "account_id":info["accountId"],"access_token":"inert-fixture-no-network","refresh_token":"inert-fixture-no-network"},
            "last_refresh":now.isoformat()}
        paths=[root/"home"/".codex_deck"/"auths"/(account_id+".json")]
        if id=="current": paths.append(root/"home"/".codex"/"auth.json")
        for path in paths:
            path.parent.mkdir(parents=True,exist_ok=True)
            path.write_text(json.dumps(auth),encoding="utf8")
current_auth=root/"home"/".codex"/"auth.json"
before=current_auth.read_bytes()
profile=root/"appdata"/"codex-deck"/"accounts.json"
profile.parent.mkdir(parents=True,exist_ok=True)
profile.write_text(json.dumps({"version":"1.0.0","accounts":accounts,"config":{
    "autoRefreshInterval":0,"hasInitialized":True,"closeBehavior":"exit","proxyMode":"system",
    "codexPath":"codex","theme":"light","autoRestartCodexOnSwitch":True,
    "skipSwitchRestartConfirm":False}},ensure_ascii=False),encoding="utf8")
with socket.socket() as s:
    s.bind(("127.0.0.1",0));port=s.getsockname()[1]
env=dict(os.environ,CODEX_DECK_FIXTURE_ROOT=str(root),
 WEBVIEW2_USER_DATA_FOLDER=str(root/"webview-qa"),
 WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=f"--remote-debugging-address=127.0.0.1 --remote-debugging-port={port}")
startup=subprocess.STARTUPINFO();startup.dwFlags|=subprocess.STARTF_USESHOWWINDOW;startup.wShowWindow=0
proc=subprocess.Popen([str(exe)],cwd=root,env=env,startupinfo=startup)
try:
    for _ in range(70):
        if proc.poll() is not None: raise RuntimeError(f"Fixture candidate exited: {proc.returncode}")
        try:
            with urlopen(f"http://127.0.0.1:{port}/json/version",timeout=1) as r: json.load(r)
            break
        except Exception: time.sleep(.4)
    else: raise RuntimeError("No isolated WebView2 port")
    with sync_playwright() as p:
        browser=p.chromium.connect_over_cdp(f"http://127.0.0.1:{port}")
        page=next(page for ctx in browser.contexts for page in ctx.pages if "tauri" in page.url)
        page.set_default_timeout(10000)
        card=lambda n: page.get_by_role("article",name=n,exact=True)
        expect(card("新登录记录").locator(".deadline")).to_contain_text("剩余订阅时间")
        expect(card("新登录记录").locator(".deadline")).to_contain_text("记录至")
        saved=json.loads(profile.read_text(encoding="utf8"))
        current=next(a for a in saved["accounts"] if a["id"]=="fixture-subscription-current")
        assert current["accountInfo"]["subscriptionActiveUntil"]==new_deadline
        assert current["accountInfo"]["subscriptionRecordedAt"]==iat*1000
        assert current["accountInfo"]["subscriptionReferencePlanType"]=="plus"
        expect(card("续费后旧账期").locator(".deck-subscription-remaining")).to_have_text("账期待确认")
        expect(card("续费后旧账期").locator(".recorded-deadline time")).to_have_text(
            datetime.fromisoformat(old_deadline).astimezone().strftime("%Y-%m-%d %H:%M:%S"))
        expect(card("续费后旧账期").locator("h3 small")).to_have_text("Plus")
        expect(card("已转免费").locator("h3 small")).to_have_text("Free")
        expect(card("网络失败缓存").locator("h3 small")).to_have_text("Plus · 缓存")
        expect(card("网络失败缓存").locator(".deck-subscription-remaining")).to_have_text("计划待确认")
        button=card("续费后旧账期").get_by_role("button",name="切换",exact=True)
        expect(button).to_be_enabled();button.click()
        expect(page.get_by_role("dialog")).to_contain_text("续费后旧账期")
        page.get_by_role("dialog").get_by_role("button",name="取消").click()
        assert current_auth.read_bytes()==before
        after=json.loads(profile.read_text(encoding="utf8"))
        assert [a["id"] for a in after["accounts"] if a["isActive"]]==["fixture-subscription-current"]
        print("PASS installed-style WebView2: new matching login claim advances old period; Plus old date pending, Free downgrade, stale cache, selectable, canceled, no auth changes")
        def click(label):
            page.get_by_role("button",name=label,exact=True).click()
        # Exercise the catalog with real WebView focus and filtered card counts.
        cards = page.get_by_role("article")
        expect(cards).to_have_count(4)
        page.keyboard.press("Control+f")
        search = page.locator(".deck-search input")
        expect(search).to_be_focused()
        search.fill("current@example.invalid")
        expect(cards).to_have_count(1)
        expect(card("新登录记录")).to_be_visible()
        search.press("Escape")
        expect(cards).to_have_count(4)
        click("高级筛选")
        page.locator(".deck-filters select").first.select_option("free")
        expect(cards).to_have_count(1)
        expect(card("已转免费")).to_be_visible()
        click("清空")
        expect(cards).to_have_count(4)
        click("高级筛选")
        click("设置")
        click("深色")
        click("保存设置")
        expect(page.locator("html")).to_have_attribute("data-theme","dark")
        page.reload()
        expect(card("新登录记录")).to_be_visible()
        expect(page.locator("html")).to_have_attribute("data-theme","dark")
        click("设置")
        click("浅色")
        click("保存设置")
        expect(page.locator("html")).to_have_attribute("data-theme","light")
        print("PASS native catalog search, Escape, plan filter, clear and theme persistence")
        click("设置")
        page.locator(".language-toggle").click()
        page.locator(".language-picker input").fill("English")
        click("English")
        click("保存设置")
        expect(page.locator("html")).to_have_attribute("lang","en")
        expect(card("新登录记录").locator(".deadline")).to_contain_text("Time remaining")
        assert json.loads(profile.read_text(encoding="utf8"))["config"]["language"] == "en"
        page.reload()
        expect(page.get_by_role("button",name="Settings",exact=True)).to_be_visible()
        page.wait_for_timeout(500)
        if os.environ.get("DECK_CAPTURE"):
            page.screenshot(path="../brand-preview/en.png",clip={"x":0,"y":0,"width":1200,"height":455})
        click("Settings")
        page.locator(".language-toggle").click()
        expect(page.locator(".language-list").get_by_role("button", name="English",exact=True)).to_have_attribute("aria-pressed","true")
        if os.environ.get("DECK_CAPTURE"):
            page.screenshot(path="../brand-preview/lang.png")
        page.locator(".language-list").get_by_role("button",name="System",exact=True).click()
        click("Save settings")
        expect(page.locator("html")).to_have_attribute("lang","zh-CN")
        assert json.loads(profile.read_text(encoding="utf8"))["config"]["language"] == "system"
        restart = page.get_by_role("switch",name="切号后自动重启桌面端")
        restart.click()
        expect(restart).to_have_attribute("aria-checked","false")
        for label,key in [("续费后旧账期","renewed"),("新登录记录","current")]:
            card(label).get_by_role("button",name="切换",exact=True).click()
            expect(card(label)).to_have_class(re.compile(r"\bcurrent\b"))
            assert json.loads(current_auth.read_bytes())["tokens"]["account_id"]=="workspace-"+key
        assert json.loads(current_auth.read_bytes())==json.loads(before)
        print("PASS native switch A -> B -> A preserved session")
        import ctypes
        user32=ctypes.windll.user32
        windows=[]
        @ctypes.WINFUNCTYPE(ctypes.c_bool,ctypes.c_void_p,ctypes.c_void_p)
        def collect(hwnd,_):
            pid=ctypes.c_ulong()
            user32.GetWindowThreadProcessId(hwnd,ctypes.byref(pid))
            title=ctypes.create_unicode_buffer(256)
            user32.GetWindowTextW(hwnd,title,256)
            if pid.value==proc.pid and title.value=="Codex Deck · 账号台": windows.append(hwnd)
            return True
        user32.EnumWindows(collect,0)
        assert len(windows)==1,windows
        hwnd=windows[0]
        for action in ["hide","minimize","open"]:
            if action=="hide":
                page.evaluate("window.__TAURI_INTERNALS__.invoke('hide_to_tray')")
                assert not user32.IsWindowVisible(hwnd)
            if action=="minimize":
                user32.ShowWindow(hwnd,6)
                assert user32.IsIconic(hwnd)
            repeats=[subprocess.Popen([str(exe)],cwd=root,env=env,startupinfo=startup) for _ in range(3)]
            try:
                for child in repeats: assert child.wait(timeout=5)==0
                for _ in range(50):
                    if user32.IsWindowVisible(hwnd) and not user32.IsIconic(hwnd): break
                    time.sleep(.1)
                assert proc.poll() is None and user32.IsWindowVisible(hwnd) and not user32.IsIconic(hwnd)
            finally:
                for child in repeats:
                    if child.poll() is None: child.terminate()
        print("PASS locale save/reload/system, 9 duplicate launches restored original HWND/PID")
finally:
    if proc.poll() is None:
        proc.terminate()
        proc.wait(timeout=15)
