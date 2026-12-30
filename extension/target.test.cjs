// Exercise the pinned provider's dispatch methods with synthetic tabs. No browser or profile.
const {test} = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const {ClientSession} = require(process.argv[2]);
const source = fs.readFileSync(process.argv[3],"utf8");
const context = source.slice(source.indexOf("    Context = class {",source.indexOf("packages/playwright-core/src/tools/backend/context.ts")));
function method(name) {
  const match = context.match(new RegExp("^      (?:async )?" + name + "\\([^\\n]*?\\) \\{[\\s\\S]*?^      \\}", "m"));
  assert.ok(match, name);
  return require("node:vm").runInNewContext("({" + match[0] + "})")[name];
}
function fixture() {
  const calls = [];
  const tab = () => ({
    page: {close:async()=>calls.push("close"),url:()=>"fixture"},
    waitForInitialized:async()=>{}, checkUrlAndNavigate:async()=>calls.push("navigate")
  });
  const sentinel=tab(), selected=tab();
  const ctx = {
    config:{extension:true}, _tabsClosedByClient:new WeakSet(), _closedCurrentTabUrls:[],
    _tabs:[sentinel,selected], _currentTab:selected,
    ensureBrowserContext:async()=>{}, maybeNotifyWebMCPToolsChanged(){},
    newTab: async()=>{calls.push("create");ctx._currentTab=tab();}
  };
  for(const op of ["ensureTab","closeTab","_onPageClosed","_setCurrentTab"])
    ctx[op]=method(op);
  return {ctx,calls,selected};
}
for(const failure of ["missing","crashed","closed"]) test(failure,async()=>{
  const {ctx,calls,selected}=fixture();
  if(failure==="missing") ctx._currentTab=undefined;
  if(failure==="crashed") selected.crashed=true;
  if(failure==="closed") {
    await ctx.ensureTab();
    ctx._onPageClosed(selected);
  }
  await assert.rejects(async()=> (await ctx.ensureTab()).checkUrlAndNavigate());
  await assert.rejects(ctx.closeTab());
  assert.deepEqual(calls,[]);
});
test("failed initial attachment is reported",async()=>{
  const session=new ClientSession({}, {tabIdsOf:()=>[5]}, {});
  session._attachableTabIds.add(5);
  session._attach=async()=>{throw Error("fixture failure")};
  session.didInitialize();
  await assert.rejects(session._handleCommand("Target.setAutoAttach",{}));
});
test("a later popup cannot supply placement",async()=>{
  const ids=[5];
  const session=new ClientSession({send(){}}, {tabIdsOf:()=>ids,claim(){}}, {});
  session._attachableTabIds.add(5);
  session.didInitialize();
  ids.push(8);
  session._targets.set(5,{});
  session._attach=async()=>({targetInfo:{targetId:"fixture"}});
  let placement;
  global.chrome={tabs:{get:async id=>({windowId:id===5?1:2}),create:async opts=>{placement=opts.windowId;return {id:9,windowId:placement};}}};
  await session._createTarget("about:blank",true);
  assert.equal(placement,1);
});
