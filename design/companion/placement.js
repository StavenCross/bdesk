// Loaded only by the extension's own disposable diagnostic popup. The test
// driver reads fixed progress labels, never IDs, page content or addresses.
async function until(check) {
    for (let attempt = 0; attempt < 400; attempt++) {
        const result = await check();
        if (result) return result;
        await new Promise(resolve => setTimeout(resolve, 50));
    }
    throw Error("fixture timeout");
}

async function prepare(target, title) {
    const {tabs, tabGroups, windows} = chrome;
    const key = await bind(target.ref, target.tabs.find(tab => tab.active).ref, {createGroup:true});
    const original = await inspect(key);
    const groupId = original.groupId;
    await tabGroups.update(groupId, {title});

    // The stock chooser adopts the original numeric group. Its display title
    // changes when the provider connects. Never locate it by the new name.
    const members = async () => {
        const group = await tabGroups.get(groupId);
        const current = await inspect(key);
        const rows = await tabs.query({groupId});
        if (group.windowId !== original.windowId || current.id !== original.id ||
            !rows.some(tab => tab.id === original.id && tab.active) ||
            rows.some(tab => tab.windowId !== original.windowId) ||
            ((await windows.get(original.windowId)).state === "minimized") !== target.minimized) {
            throw Error("target changed");
        }
        return rows;
    };
    return {key, original, members};
}

async function runPlacement() {
    const {tabs, windows} = chrome;
    const target = await until(async () => {
        const rows = await inventory();
        return rows.length === 3 && rows.find(row => row.minimized);
    });
    const first = await prepare(target, "BdeskFixtureGroup");
    const {key, original, members} = first;
    const peer = !observeClose && await prepare(
        (await inventory()).find(row => !row.minimized && row.tabs.some(tab => tab.active)),
        "BdeskSecondFixture"
    );
    document.title = "BdeskBound";
    if (observeClose) {
        // Restoring the synthetic window signals that the Rust task is suspended.
        await until(async () => (await windows.get(original.windowId)).focused);
        await tabs.remove(original.id);
        await new Promise(resolve => setTimeout(resolve, 1500));
        const survivors = await tabs.query({windowType: "normal"});
        if (survivors.length !== 2 || survivors.some(t => t.id === original.id)) throw Error("still present");
        let added = false;
        tabs.onCreated.addListener(() => { added = true; });
        document.title = "BdeskGone";
        // Focus can change on its own. Rust signals after both handback calls.
        await new Promise(resolve => document.addEventListener("keydown", resolve, {once: true}));
        const remaining = await tabs.query({windowType: "normal"});
        const same = survivors.every(s => remaining.some(t => t.id === s.id));
        document.title = !added && remaining.length === 2 && same ? "BdeskAfterClean" : "BdeskAfterExtra";
        return;
    }
    // A chooser can temporarily activate a new tab. Verify both groups
    // after the Rust driver has selected and edited both synthetic pages.
    await until(async () => (await members()).length === 2);
    if ((await peer.members()).length !== 1) throw Error("wrong sibling");
    // A sibling created by the provider belongs to the same active group.
    const free = await inventory();
    if (free.find(row => row.minimized)?.tabs.length !== 0) {
        document.title = "BdeskPairExposed";
        return;
    }
    await release(peer.key);
    await release(key);
    document.title = "BdeskPair";
}

runPlacement().catch(() => {document.title = "BdeskFailed";});
