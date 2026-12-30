// Isolated MV3 study. No external message handler, page access or debugger.
// Session storage survives worker suspension, but not a new Chrome session.
const session = chrome.storage.session;
const ref = () => crypto.randomUUID();
const serial = operation => navigator.locks.request("bdesk-task", operation);

// Playwright can add siblings after the initial selection. Recheck live
// membership on bind as well, since a chooser can still hold an older list.
function reserved(tasks, tabs) {
    const ids = new Set(Object.values(tasks).map(task => task.id));
    const groups = new Set(tabs.filter(t => ids.has(t.id) && t.groupId >= 0).map(t => t.groupId));
    // The original can close while the provider still holds the group.
    for (const task of Object.values(tasks)) if (task.groupId >= 0) groups.add(task.groupId);
    for (const tab of tabs) if (groups.has(tab.groupId)) ids.add(tab.id);
    return ids;
}

function inventory() {
    return serial(async () => {
        // Refresh one shared snapshot. A second chooser must not invalidate
        // an unchanged window or recycle a moved tab's reference.
        const {snapshot: previous = {}, tasks = {}} = await session.get(["snapshot","tasks"]);
        const windowRefs = new Map(Object.entries(previous).map(([key, row]) => [row.windowId, key]));
        const snapshot = {};
        const rows = [];
        const windows = await chrome.windows.getAll({populate:true, windowTypes:["normal"]});
        for (const window of windows) {
            if (window.incognito || !window.tabs?.length) continue;
            const busy = reserved(tasks, window.tabs);
            const key = windowRefs.get(window.id) ?? ref();
            const oldTabs = new Map(Object.entries(previous[key]?.tabIds ?? {}).map(([token,id]) => [id,token]));
            const tabIds = {};
            const tabs = window.tabs.filter(t => !t.incognito && !busy.has(t.id)).map(t => {
                const token = oldTabs.get(t.id) ?? ref();
                tabIds[token] = t.id;
                return {ref:token, position:t.index, active:t.active};
            });
            snapshot[key] = {windowId:window.id, tabIds};
            rows.push({ref:key, minimized:window.state === "minimized", focused:window.focused, tabs});
        }
        await session.set({snapshot});
        return rows;
    });
}

async function verify(binding) {
    if (!binding) throw Error("stale task");
    const tab = await chrome.tabs.get(binding.id);
    if (tab.incognito || tab.windowId !== binding.windowId) throw Error("target changed");
    return {id:tab.id, windowId:tab.windowId, groupId:tab.groupId};
}

// Omit the tab reference only for an explicitly requested new background tab.
function bind(windowRef, tabRef, {createGroup = false} = {}) {
    return serial(async () => {
        const {snapshot = {}, tasks = {}} = await session.get(["snapshot","tasks"]);
        const target = snapshot[windowRef];
        if (!target || !Number.isInteger(target.windowId)) throw Error("stale window");
        const windowId = target.windowId;
        const window = await chrome.windows.get(windowId, {populate:true});
        if (window.incognito || window.type !== "normal") throw Error("wrong window");
        const id = tabRef === undefined
            ? (await chrome.tabs.create({url:"about:blank", windowId, active:false})).id
            : target.tabIds[tabRef];
        if (!Number.isInteger(id)) throw Error("stale tab");
        if (reserved(tasks, window.tabs).has(id)) throw Error("busy");
        const key = ref();
        const binding = await verify({id,windowId});
        if (createGroup) {
            if (binding.groupId !== -1) throw Error("already grouped");
            binding.groupId = await chrome.tabs.group({tabIds:[id], createProperties:{windowId}});
        }
        tasks[key] = binding;
        await session.set({tasks});
        return key;
    });
}

function inspect(key) {
    return serial(async () => verify((await session.get("tasks")).tasks?.[key]));
}

// Forget a task without touching the tab, including after a move or closure.
function release(key) {
    return serial(async () => {
        const {tasks = {}} = await session.get("tasks");
        delete tasks[key];
        await session.set({tasks});
    });
}
