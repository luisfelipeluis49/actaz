// The QR code of the second factor is drawn in the page (#519).
import assert from 'node:assert/strict';
import { test } from 'node:test';

import { qrPath } from '../resources/js/lib/qr-path.js';

const URI = 'otpauth://totp/ActaZ:ana@escritorio.test?secret=JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP&issuer=ActaZ';

/** The dark modules named by the path. */
function modules(path) {
    return new Set([...path.matchAll(/M(\d+) (\d+)h1v1h-1z/g)].map(([, x, y]) => `${x},${y}`));
}

await test('draws the three corner patterns inside a quiet zone of four modules', () => {
    const { path, size } = qrPath(URI);
    const dark = modules(path);
    const last = size - 5;
    for (const corner of [`4,4`, `${last},4`, `4,${last}`]) assert.ok(dark.has(corner), corner);
    for (const module of dark) {
        const [x, y] = module.split(',').map(Number);
        assert.ok(x >= 4 && y >= 4 && x <= last && y <= last, module);
    }
    assert.equal((size - 8 - 17) % 4, 0, 'a size that QR codes have');
});

await test('another key gives another code', () => {
    assert.notEqual(qrPath(URI).path, qrPath(URI.replace('JBSW', 'KBSW')).path);
});
