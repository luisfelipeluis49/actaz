// Every entry of the sidebar, of "Novo" and of the command menu is listed in `nav-access.json`, which
// `tests/nav_access.rs` compares with what the server allows each profile (#519).
import assert from 'node:assert/strict';
import { readFileSync, writeFileSync } from 'node:fs';
import { test } from 'node:test';

import { bundle, readRepoFile } from './support/bundle.mjs';

const nav = await bundle('resources/js/layouts/erp/nav.ts', 'nav-access');
const commands = await bundle('resources/js/layouts/erp/commands.ts', 'nav-access-commands');
const FILE = 'resources/js/layouts/erp/nav-access.json';

function entry(menu, item) {
    return {
        menu,
        label: item.label,
        href: item.href,
        permissions: item.permission ? [item.permission].flat() : [],
        administratorOnly: Boolean(item.administratorOnly),
        followUps: Boolean(item.requiresFollowUpEligibility),
    };
}

/** The pages of the quick actions of the command menu; the theme actions lead nowhere. */
function quickActionPages() {
    const visited = [];
    const actions = { navigate: (href) => visited.push(href), setTheme: () => {}, resolvedTheme: 'light' };
    const [quick] = commands.buildCommandGroups([], actions);
    for (const item of quick.items) {
        const before = visited.length;
        item.onSelect();
        if (visited.length > before) visited[visited.length - 1] = { label: item.label, href: visited.at(-1) };
    }
    return visited;
}

function listed() {
    const sidebar = nav.NAV_SECTIONS.flatMap((section) => nav.flattenNavItems(section.items));
    return [
        ...sidebar.map((item) => entry('sidebar', item)),
        ...nav.QUICK_LINKS.map((item) => entry('new', item)),
        ...quickActionPages().map((item) => entry('command', item)),
        entry('account', { label: 'Minha conta', href: nav.ACCOUNT_PATH }),
        // Added to Administração when the server shares the checklist of the site identity.
        { ...entry('sidebar', { label: 'Identidade do site', href: nav.SITE_IDENTITY_PATH }), siteIdentity: true },
    ];
}

await test('nav-access.json lists every entry of the menus', () => {
    const expected = listed();
    if (process.env.UPDATE_NAV_ACCESS) writeFileSync(readRepoFile(FILE), `${JSON.stringify(expected, null, 4)}\n`);
    const written = JSON.parse(readFileSync(readRepoFile(FILE), 'utf8'));
    assert.deepEqual(written, expected, 'run with UPDATE_NAV_ACCESS=1, then vp fmt and cargo test nav_access');
});
