import assert from 'node:assert/strict';
import { test } from 'node:test';
import { areaOf, errorWords } from '../resources/js/lib/error-page.ts';

const words = (title) => ({ title, detail: `${title}: o que fazer` });
const texts = {
    403: words('Sem acesso'),
    404: words('Não encontrada'),
    419: words('Sessão expirada'),
    fallback: words('Não foi possível'),
};

await test('a CSRF token-mismatch 403 shows the session-expired text', () => {
    const shown = errorWords({ status: 403, message: 'CSRF token mismatch.' }, texts);
    assert.equal(shown.title, 'Sessão expirada');
    assert.equal(shown.reason, null);
});

await test('a refusal keeps our reason and never shows the framework English', () => {
    assert.equal(
        errorWords({ status: 403, message: 'Acesso negado ao caso.' }, texts).reason,
        'Acesso negado ao caso.',
    );
    assert.equal(errorWords({ status: 403, message: 'This action is unauthorized.' }, texts).reason, null);
});

await test('other statuses show only our words', () => {
    assert.deepEqual(errorWords({ status: 404, message: 'No query results' }, texts), {
        ...texts[404],
        reason: null,
    });
    assert.equal(errorWords({ status: 418, message: 'x' }, texts).title, 'Não foi possível');
});

await test('the way back stays in the area of the address', () => {
    for (const [url, area] of [
        ['/erp/juridico/processos?q=a', 'erp'],
        ['/adm/users', 'erp'],
        ['/seguranca/2fa', 'erp'],
        ['/portal/casos/3', 'portal'],
        ['/convites/abc', 'login'],
        ['/login', 'login'],
        ['/seguranca', 'site'],
        ['/erpx', 'site'],
    ]) {
        assert.equal(areaOf(url), area, url);
    }
});
