import assert from 'node:assert/strict';
import { test } from 'node:test';
import { errorMessage } from '../resources/js/lib/error-message.js';

const texts = { 404: 'Página não encontrada', 419: 'Sessão expirada.', fallback: 'Não foi possível concluir' };

await test('a CSRF token-mismatch 403 shows the session-expired text', () => {
    assert.equal(errorMessage({ status: 403, message: 'CSRF token mismatch.' }, texts), texts[419]);
});

await test('a plain 403 keeps the server message', () => {
    assert.equal(errorMessage({ status: 403, message: 'Acesso negado ao caso.' }, texts), 'Acesso negado ao caso.');
});

await test('419 still maps to the session-expired text and unknown statuses use the fallback', () => {
    assert.equal(errorMessage({ status: 419, message: 'x' }, texts), texts[419]);
    assert.equal(errorMessage({ status: 404, message: 'x' }, texts), texts[404]);
    assert.equal(errorMessage({ status: 418, message: 'x' }, texts), texts.fallback);
});
