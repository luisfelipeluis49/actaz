/** Pure UI derivations of a filing package's state, mirroring the server rules of `services/court_filing`. */
import type { PackageDetail } from './types';

export type StepKey = 'draft' | 'preflight' | 'confirmation' | 'doubleCheck' | 'filing';
export type StepState = 'done' | 'current' | 'pending';

export interface FilingAccess {
    canManage: boolean;
    canDoubleCheck: boolean;
    currentUserId: number | null;
}

export function isTerminal(status: string): boolean {
    return status === 'filed' || status === 'cancelled';
}

/** Attach, detach and pre-check: refused by the server once terminal or while submitting. */
export function isEditable(pkg: PackageDetail, access: FilingAccess): boolean {
    return access.canManage && !isTerminal(pkg.status) && pkg.status !== 'submitting';
}

/** Recovery escape hatch: any flagged package holding a court protocol (except filed/submitting) accepts manual receipt. */
export function isFlaggedProtocolRecovery(pkg: PackageDetail): boolean {
    return (
        Boolean(pkg.handoff_requires_court_check) &&
        Boolean(pkg.protocol_number) &&
        pkg.status !== 'filed' &&
        pkg.status !== 'submitting'
    );
}

/** Cancelling a flagged package that already received a CONFIRMED court protocol is refused by the server. */
export function canCancel(pkg: PackageDetail, access: FilingAccess): boolean {
    return (
        isEditable(pkg, access) &&
        !(pkg.handoff_requires_court_check && Boolean(pkg.protocol_number) && !pkg.protocol_unconfirmed)
    );
}

/** `ensure_confirmable`: pre-check passed and ready for confirmation (or re-confirming after a hand-off). */
export function canConfirm(pkg: PackageDetail, access: FilingAccess): boolean {
    const state = pkg.status === 'ready_for_confirmation' || pkg.status === 'handoff_required';
    return access.canManage && pkg.preflight_passed && state;
}

export function awaitingDoubleCheck(pkg: PackageDetail): boolean {
    return pkg.status === 'confirmed' && pkg.double_check_required && !pkg.double_checked_at;
}

export function isConfirmer(pkg: PackageDetail, access: FilingAccess): boolean {
    return access.currentUserId !== null && access.currentUserId === pkg.confirmed_by_user_id;
}

export function isReviewer(pkg: PackageDetail, access: FilingAccess): boolean {
    return access.currentUserId !== null && access.currentUserId === pkg.double_checked_by_user_id;
}

/** Two-person rule: a reviewer other than the confirmer, holding `law.deadlines.double_check`. */
export function canApproveDoubleCheck(pkg: PackageDetail, access: FilingAccess): boolean {
    return awaitingDoubleCheck(pkg) && access.canDoubleCheck && !isConfirmer(pkg, access);
}

/** `verify_confirmation`: confirmed, double-checked when required, and not filed by the reviewer. */
export function readyForReceipt(pkg: PackageDetail): boolean {
    return pkg.status === 'confirmed' && (!pkg.double_check_required || Boolean(pkg.double_checked_at));
}

export function canFile(pkg: PackageDetail, access: FilingAccess): boolean {
    return access.canManage && readyForReceipt(pkg) && !isReviewer(pkg, access);
}

/** Manual receipt upload is available on confirmed, handoff_required (confirmed), or any flagged+protocol package. */
export function readyForManualReceipt(pkg: PackageDetail): boolean {
    if (isFlaggedProtocolRecovery(pkg)) return true;
    const allowedStatus =
        pkg.status === 'confirmed' || (pkg.status === 'handoff_required' && Boolean(pkg.confirmed_at));
    return allowedStatus && (!pkg.double_check_required || Boolean(pkg.double_checked_at));
}

export function canRecordManualReceipt(pkg: PackageDetail, access: FilingAccess): boolean {
    return access.canManage && readyForManualReceipt(pkg) && !isReviewer(pkg, access);
}

function confirmationDone(pkg: PackageDetail): boolean {
    return ['confirmed', 'submitting', 'filed'].includes(pkg.status);
}

function currentStep(pkg: PackageDetail): StepKey {
    if (pkg.status === 'filed') return 'filing';
    if (awaitingDoubleCheck(pkg)) return 'doubleCheck';
    if (confirmationDone(pkg)) return 'filing';
    if (pkg.preflight_passed) return 'confirmation';
    return pkg.status === 'draft' && !pkg.preflight_report?.items ? 'draft' : 'preflight';
}

export function workflowSteps(pkg: PackageDetail): StepKey[] {
    const steps: StepKey[] = ['draft', 'preflight', 'confirmation'];
    if (pkg.double_check_required) steps.push('doubleCheck');
    steps.push('filing');
    return steps;
}

/** Each step's state for the progress banner; a cancelled package keeps its progress but has no current step. */
export function stepStates(pkg: PackageDetail): Record<StepKey, StepState> {
    const steps = workflowSteps(pkg);
    const current = steps.indexOf(currentStep(pkg));
    const states = {} as Record<StepKey, StepState>;
    steps.forEach((step, index) => {
        if (pkg.status === 'filed' || index < current) states[step] = 'done';
        else if (index === current && pkg.status !== 'cancelled') states[step] = 'current';
        else states[step] = 'pending';
    });
    return states;
}
