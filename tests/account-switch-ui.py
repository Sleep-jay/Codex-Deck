"""UI regression: python tests/account-switch-ui.py (after npm run build).
Requires Python Playwright and Microsoft Edge. All IPC is simulated in memory.
There are no real credentials, account files, Codex processes or network calls.
"""
from pathlib import Path
from urllib.parse import urlsplit

from playwright.sync_api import expect, sync_playwright

dist = Path(__file__).resolve().parents[1] / "dist"
bridge = """
const accounts = [
  ['current','plus','2099-01-01','ok'],
  ['ended','plus','2001-01-01','ok'],
  ['free','free',null,'ok'],
  ['unknown','plus',null,'error'],
  ['empty-quota','plus','2099-01-01','ok'],
  ['healthy','plus','2099-01-01','ok'],
  ['login-expired','plus','2001-01-01','expired'],
  ['missing-login','free',null,'missing_token'],
  ['stale-login','plus','2099-01-01','stale_token'],
  ['missing-identity','team',null,'missing_account_id']
].map(([id,plan,day,status])=>({
  id, alias:'Fixture '+id, isActive:id==='current',
  accountInfo:{email:id+'@example.invalid',accountId:id,userId:id,planType:plan,
    subscriptionActiveUntil:day?day+'T00:00:00Z':undefined},
  usageInfo:{status,lastUpdated:String(Date.now()),fiveHourLimit:{percentLeft:id==='empty-quota'?0:90},weeklyLimit:{percentLeft:50},
    subscription:status==='ok'?{status:'confirmed',planType:plan,checkedAt:String(Date.now()),lastConfirmedAt:String(Date.now())}:undefined}
}));
let cfg={autoRefreshInterval:0,hasInitialized:true,closeBehavior:'tray',codexPath:'codex',
  autoRestartCodexOnSwitch:true,skipSwitchRestartConfirm:false};
const calls=[],listeners={},callbacks={};let serial=0;
window.qa={calls,emit:(name,payload)=>listeners[name].forEach(i=>callbacks[i]({payload}))};
window.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener(){}};
window.__TAURI_INTERNALS__={metadata:{currentWindow:{label:'main'}},
  transformCallback: f=>{callbacks[++serial]=f;return serial;},
  invoke:async(cmd,a={})=>{
    if(cmd==='plugin:event|listen'){(listeners[a.event]||=[]).push(a.handler);return a.handler;}
    if(cmd==='load_accounts_store')return JSON.stringify({version:'1.0.0',accounts,config:cfg});
    if(cmd==='read_codex_auth')throw 'No credential files in this UI fixture';
    if(cmd==='set_active_account'){
      // Leave the startup fixture card selected; native identity sync is outside this UI test.
      if(a.accountId)accounts.forEach(x=>x.isActive=x.id===a.accountId);
    }
    if(cmd==='switch_codex_account'){
      calls.push(['switch',a.accountId,a.restartDesktop]);
      return await new Promise(resolve=>{window.qa.finish=()=>resolve({appRestarted:false,cliRestarted:false});});
    }
    if(cmd==='get_codex_wham_usage'){
      calls.push(['check',a.accountId]);
      if(window.qa.recovered===a.accountId)return {status:'ok',usage:{last_updated:String(Date.now())}};
      return {status:accounts.find(x=>x.id===a.accountId).usageInfo.status};
    }
    if(cmd==='update_account_usage')accounts.find(x=>x.id===a.accountId).usageInfo=a.usageInfo;
    if(cmd==='start_codex_login'){calls.push(['official-login']);return {status:'cancelled'};}
    if(cmd==='get_proxy_status')return {mode:'system',summary:'fixture',source:'fixture',endpoint:null};
  }
};
"""

def serve(route):
    url = urlsplit(route.request.url)
    path = (dist / (url.path.lstrip("/") or "index.html")).resolve()
    if url.netloc != "deck.invalid" or not path.is_relative_to(dist) or not path.is_file():
        return route.abort()
    kind = {".svg":"image/svg+xml",".html": "text/html", ".css": "text/css", ".js": "text/javascript"}.get(path.suffix, "application/octet-stream")
    return route.fulfill(path=path, content_type=kind)

with sync_playwright() as p:
    browser = p.chromium.launch(channel="msedge", headless=True)
    page = browser.new_page(viewport={"width":1200,"height":800}, locale="zh-CN")
    page.set_default_timeout(6000)
    errors=[]
    page.on("pageerror", lambda e:errors.append(str(e)))
    page.route("**/*", serve)
    page.add_init_script(bridge)
    page.goto("http://deck.invalid/")
    card=lambda id:page.get_by_role("article",name="Fixture "+id,exact=True)
    dialog=page.get_by_role("dialog")
    expect(card("current").locator("button.deck-switch")).to_have_count(0)
    expect(card("ended").get_by_text("账期待确认",exact=True)).to_be_visible()
    for id in ("ended","free","unknown","empty-quota","healthy"):
        button=card(id).get_by_role("button",name="切换",exact=True)
        expect(button).to_be_enabled()
        button.click()
        expect(dialog).to_contain_text("Fixture "+id)
        dialog.get_by_role("button",name="取消").click()
        print(id+": switch available; confirmation cancellable")
    for id in ("login-expired","missing-login","stale-login","missing-identity"):
        card(id).get_by_role("button",name="重新登录",exact=True).click()
        expect(page.get_by_text("已取消快速登录", exact=True)).to_be_visible()
    assert page.evaluate("window.qa.calls.filter(x=>x[0]==='official-login').length")==4
    page.evaluate("window.qa.recovered='stale-login'")
    card("stale-login").get_by_role("button",name="重新登录",exact=True).click()
    expect(dialog).to_contain_text("Fixture stale-login")
    dialog.get_by_role("button",name="取消").click()
    assert page.evaluate("window.qa.calls.filter(x=>x[0]==='official-login').length")==4
    assert page.evaluate("window.qa.calls.every(x=>x[0]!=='switch')")
    page.evaluate("window.qa.emit('tray-account-switch-requested',{accountId:'ended'})")
    expect(dialog).to_contain_text("Fixture ended")
    dialog.get_by_role("button",name="切换并重启").click()
    expect(card("free").get_by_role("button",name="切换")).to_be_disabled()
    page.wait_for_function("typeof window.qa.finish==='function'")
    assert page.evaluate("window.qa.calls.filter(x=>x[0]==='switch')")==[["switch","ended",True]]
    page.evaluate("window.qa.finish()")
    expect(card("ended").locator("button.deck-switch")).to_have_count(0)
    expect(card("free").get_by_role("button",name="切换")).to_be_enabled()
    assert not errors,errors
    browser.close()
    print("PASS: expired/free/unknown/no-quota/valid, four login states, current, tray, lock and recovery")
