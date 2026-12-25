// Every code the signing service writes to a request's history has words on the screen (#519).
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import { test } from 'node:test';

import { signatureEventWords } from '../resources/js/i18n/codes.ts';

const SERVICE = 'src/services/signing';

await test('no code of the signing history is without words', () => {
    const source = readdirSync(SERVICE)
        .map((name) => readFileSync(`${SERVICE}/${name}`, 'utf8'))
        .join('\n');
    /* The quoted code that is an argument of a call that writes an event. */
    const calls = source.matchAll(/\b(?:log_event|mark_failed|mark_failed_in_tx)\(([^;]*?)\)\s*(?:\.await|;)/g);
    const written = new Set([...calls].flatMap(([, args]) => [...args.matchAll(/"([a-z_]+)"/g)].map((m) => m[1])));
    assert.ok(written.size >= 12, `found only ${[...written].join(', ')}`);
    assert.deepEqual(
        [...written].filter((code) => !(code in signatureEventWords)),
        [],
    );
});
