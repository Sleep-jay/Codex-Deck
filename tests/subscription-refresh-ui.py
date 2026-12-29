"""Production-bundle account subscription UI test; synthetic in-memory IPC, no credentials/network."""
import json
import re
from pathlib import Path
from urllib.parse import urlsplit
from playwright.sync_api import expect, sync_playwright

dist = Path(__file__).resolve().parents[1] / "dist"
bridge = """
const stamp = Date.now(), past = new Date(stamp-3600000).toISOString(), future = new Date(stamp+86400000*22).toISOString();
const confirmed=(plan, time=stamp)=>({status:'confirmed',planType:plan,checkedAt:String(time),lastConfirmedAt:String(time)});
const accounts=[
 ['current','plus',future,confirmed('plus')],
 ['renewed','plus',past,null],
 ['expired','plus',past,confirmed('plus')],
 ['cancelled','plus',future,confirmed('plus')],
 ['free','free',null,confirmed('free')],
 ['network','plus',past,confirmed('plus')],
 ['missing','plus',past,null],
 ['old-cache','plus',future,confirmed('plus',stamp-3*3600000)]
].map(([id,plan,day,subscription])=>({id,alias:'Fixture '+id,isActive:id==='current',
 accountInfo:{email:id+'@example.invalid',accountId:id,userId:id,planType:plan,subscriptionActiveUntil:day,
 subscriptionRecordedAt:stamp-86400000},
 usageInfo:{status:'ok',lastUpdated:String(stamp),subscription,fiveHourLimit:{percentLeft:0},weeklyLimit:{percentLeft:50}}}));
let config={autoRefreshInterval:0,hasInitialized:true,closeBehavior:'tray',proxyMode:'system',
 codexPath:'codex',autoRestartCodexOnSwitch:false};
const calls=[];window.qa={calls};
window.__TAURI_EVENT_PLUGIN_INTERNALS__={unregisterListener(){}};
window.__TAURI_INTERNALS__={metadata:{currentWindow:{label:'main'}},transformCallback:()=>1,
 invoke:async(cmd,a={})=>{
  if(cmd==='plugin:event|listen')return 1;
  if(cmd==='load_accounts_store')return JSON.stringify({version:'1.0.0',accounts,config});
  if(cmd==='read_codex_auth')throw 'No live credential files';
  if(cmd==='get_proxy_status')return {mode:'system',summary:'fixture',source:'fixture'};
  if(cmd==='get_codex_wham_usage'){
   const now=Date.now();calls.push(['refresh',a.accountId]);
   const usage={last_updated:String(now),five_hour_percent_left:0};
   if(a.accountId==='renewed' && calls.filter(x=>x[1]==='renewed').length>1)
    return {status:'ok',usage,plan_type:'plus',subscription:{...confirmed('plus',now),
     billing:{kind:'renew',deadlineMs:now+30*86400000-3000,expiresAtMs:now+30*86400000+21600000}}};
   if(a.accountId==='renewed')return {status:'ok',usage,plan_type:'plus',subscription:confirmed('plus',now)};
   if(a.accountId==='expired')return {status:'ok',usage,plan_type:'free',subscription:confirmed('free',now)};
   if(a.accountId==='network')return {status:'error',message:'offline',subscription:{status:'unavailable',checkedAt:String(now)}};
   if(a.accountId==='missing')return {status:'ok',usage,plan_type:'plus',subscription:{status:'unknown',checkedAt:String(now)}};
   return {status:'ok',usage,subscription:confirmed('plus',now)};
  }
  if(cmd==='update_account_usage'){
   const account=accounts.find(x=>x.id===a.accountId), next=a.usageInfo, previous=account.usageInfo;
   let observation=next.subscription;
   if(observation?.status!=='confirmed'&&previous.subscription) observation={...observation,planType:previous.subscription.planType,lastConfirmedAt:previous.subscription.lastConfirmedAt};
   account.usageInfo={...(next.status==='error'?{...previous,status:'error',message:next.message}:next),subscription:observation};
  }
 }};
"""

def serve(route):
    url=urlsplit(route.request.url)
    path=(dist/(url.path.lstrip("/") or "index.html")).resolve()
    if url.netloc!="deck.invalid" or not path.is_relative_to(dist) or not path.is_file():
        return route.abort()
    return route.fulfill(path=path,content_type={".svg":"image/svg+xml",".html":"text/html",".js":"text/javascript",".css":"text/css"}.get(path.suffix,"application/octet-stream"))

with sync_playwright() as p:
    browser=p.chromium.launch(channel="msedge",headless=True)
    page=browser.new_page(viewport={"width":1200,"height":900},locale="zh-CN")
    errors=[];page.on("pageerror",lambda e:errors.append(str(e)))
    page.route("**/*",serve);page.add_init_script(bridge);page.goto("http://deck.invalid/")
    page.set_default_timeout(6000)
    card=lambda id:page.get_by_role("article",name="Fixture "+id,exact=True)
    refresh=lambda id:card(id).locator("button.deck-refresh").click()
    expect(card("renewed").locator(".deck-subscription-remaining")).to_have_text("计划待确认")
    expect(card("renewed").locator(".recorded-deadline time")).to_be_visible()
    refresh("renewed")
    expect(card("renewed").locator(".recorded-deadline time")).to_have_attribute("data-elapsed","true")
    expect(card("renewed").locator("h3 small")).to_have_text("Plus")
    expect(card("renewed").locator(".deck-subscription-remaining")).to_have_text("账期待确认")
    expect(card("renewed").locator(".deadline")).to_contain_text("计划确认")
    expect(card("renewed").get_by_role("button",name="切换",exact=True)).to_be_enabled()
    refresh("expired")
    expect(card("expired").locator("h3 small")).to_have_text("Free")
    expect(card("expired").locator(".deck-subscription-remaining")).to_have_text("当前 Free")
    expect(card("cancelled").locator(".deadline")).to_contain_text("剩余订阅时间")
    expect(card("cancelled").locator("h3 small")).to_have_text("Plus")
    expect(card("free").locator(".deck-subscription-remaining")).to_have_text("当前 Free")
    refresh("network")
    expect(card("network").locator("h3 small")).to_have_text("Plus · 缓存")
    expect(card("network").locator(".deck-subscription-remaining")).to_have_text("计划待确认")
    expect(card("network").locator(".deadline")).to_contain_text("计划确认")
    expect(card("network").locator(".amount").first).to_have_text("0%")
    refresh("missing")
    expect(card("missing").locator("h3 small")).to_have_text("Plus · 登录记录")
    expect(card("missing").locator(".deck-subscription-remaining")).to_have_text("计划待确认")
    expect(card("old-cache").locator("h3 small")).to_have_text("Plus · 缓存")
    refresh("renewed")
    expect(card("renewed").locator(".deadline")).to_contain_text("剩余订阅时间")
    expect(card("renewed").locator(".deadline")).to_contain_text("续费")
    expect(card("renewed").locator(".duration")).to_contain_text("29天")
    expect(card("renewed").locator(".deadline")).to_have_attribute("title", re.compile("权益截止"))
    assert page.locator('[data-situation="expired"]').count()==0
    assert page.evaluate("window.qa.calls.map(x=>x[1])")==["renewed","expired","network","missing","renewed"]
    assert not errors,errors
    browser.close()
print("PASS renewed Plus with old date, true Free downgrade, valid reference, free, failed/missing metadata, stale cache, zero quota and switch")

# All installed display languages, including fallback and regional tags.
with sync_playwright() as p:
    browser=p.chromium.launch(channel="msedge",headless=True)
    languages=json.loads((dist.parent/"src/languages.json").read_text(encoding="utf8"))
    for code in [*languages,"zh-HK","de-AT","en-GB","xx-ZZ"]:
        page=browser.new_page(viewport={"width":1200,"height":800},locale="zh-CN")
        page.route("**/*",serve)
        page.add_init_script(bridge.replace("if(cmd==='plugin:event|listen')",f"if(cmd==='system_language') return '{code}'; if(cmd==='plugin:event|listen')"))
        page.goto("http://deck.invalid/")
        lang={"zh-HK":"zh-TW","de-AT":"de","en-GB":"en","xx-ZZ":"en"}.get(code,code)
        expect(page.locator("html")).to_have_attribute("lang",lang)
        expect(page.locator("html")).to_have_attribute("dir","rtl" if lang in ("ar","fa") else "ltr")
        expect(page.locator("article").first).to_be_visible()
        assert page.evaluate("document.documentElement.scrollWidth <= innerWidth"),code
        if lang in ("de","ar","ja"):
            import os
            if os.getenv("DECK_CAPTURE"):
                page.screenshot(path=f"../brand-preview/{lang}.png",clip={"x":0,"y":0,"width":1200,"height":455})
        page.close()
    print("PASS 22 locales + 4 region/fallback checks")
    browser.close()
