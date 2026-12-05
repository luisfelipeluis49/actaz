import assert from 'node:assert/strict';
import { test } from 'node:test';
import {
    canSubmitSettlement,
    pendingSettlementPreview,
    settlePreviewResult,
} from '../resources/js/lib/settlement-preview-state.js';

await test('a new charge preview clears the stale amount and blocks settlement', () => {
    const state = pendingSettlementPreview();
    assert.deepEqual(state, { pending: true, extraBrl: '', error: null });
    assert.equal(canSubmitSettlement(false, state.pending), false);
});

await test('preview errors clear the amount and manual overrides survive a successful preview', () => {
    assert.deepEqual(
        settlePreviewResult({
            currentExtraBrl: '25,00',
            previewExtraBrl: '',
            previewError: 'índice não cadastrado',
            manualOverride: false,
        }),
        { pending: false, extraBrl: '', error: 'índice não cadastrado' },
    );
    assert.deepEqual(
        settlePreviewResult({
            currentExtraBrl: '0,00',
            previewExtraBrl: '10,00',
            previewError: null,
            manualOverride: true,
        }),
        { pending: false, extraBrl: '0,00', error: null },
    );
    assert.equal(canSubmitSettlement(false, false), true);
    assert.equal(canSubmitSettlement(true, false), false);
});
