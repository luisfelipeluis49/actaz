export function pendingSettlementPreview() {
    return { pending: true, extraBrl: '', error: null };
}

export function settlePreviewResult({ currentExtraBrl, previewExtraBrl, previewError, manualOverride }) {
    if (previewError) return { pending: false, extraBrl: '', error: previewError };
    return {
        pending: false,
        extraBrl: manualOverride ? currentExtraBrl : previewExtraBrl,
        error: null,
    };
}

export function canSubmitSettlement(processing, previewPending) {
    return !processing && !previewPending;
}
