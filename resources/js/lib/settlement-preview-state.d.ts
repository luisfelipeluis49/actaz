export type SettlementPreviewResult = {
    pending: boolean;
    extraBrl: string;
    error: string | null;
};

export function pendingSettlementPreview(): SettlementPreviewResult;
export function settlePreviewResult(input: {
    currentExtraBrl: string;
    previewExtraBrl: string;
    previewError: string | null;
    manualOverride: boolean;
}): SettlementPreviewResult;
export function canSubmitSettlement(processing: boolean, previewPending: boolean): boolean;
