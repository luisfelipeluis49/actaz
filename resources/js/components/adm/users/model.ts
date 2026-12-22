import { router } from '@inertiajs/react';

import type { supervisionText } from '../../../i18n/crm';
import type { BadgeTone } from '../../ui';
import type { VisitDone } from '../useGuardedVisit';
import type { OabRegistration } from '../OabRegistrations';

/** Types, formatting and server actions for /adm/usuarios (Erp/Adm/Users). */

export interface MemberRow {
    id: number;
    practice_areas: string[];
    user_id: number;
    name: string;
    email: string;
    profile_id: number;
    profile_label: string;
    supervision_kind: keyof typeof supervisionText.kinds | null;
    supervisor_membership_id: number | null;
    active: boolean;
    status: 'convidado' | 'ativo' | 'suspenso' | 'removido';
    removed: boolean;
    last_accessed_at: string | null;
    invited_at: string | null;
    invite_expires_at: string | null;
    suspended_at: string | null;
    suspension_reason: string | null;
    revision: number;
    oab_registrations: OabRegistration[];
}

export interface ProfileSodConflict {
    rule_key: string;
    title_pt: string;
    left_permission: string;
    right_permission: string;
}

export interface ProfileOption {
    id: number;
    name: string;
    label_pt: string;
    description: string;
    sod_conflicts: ProfileSodConflict[];
}

export interface SodRuleSpec {
    key: string;
    title_pt: string;
    description_pt: string;
    refusal_pt: string;
    left_permission: string;
    right_permission: string;
}

export interface SodOverrideRow {
    id: number;
    rule_key: string;
    justification: string;
    relaxed_by_user_id: number;
    relaxed_at: string;
}

export function formatDatePtBr(iso: string | null): string {
    if (!iso) return 'Nunca';
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return iso;
    return d.toLocaleString('pt-BR', { timeZone: 'America/Sao_Paulo' });
}

export function statusBadge(member: MemberRow): {
    label: string;
    tone: BadgeTone;
} {
    if (member.removed || member.status === 'removido') return { label: 'Removido', tone: 'neutral' };
    if (member.status === 'suspenso') return { label: 'Suspenso', tone: 'warning' };
    if (member.status === 'convidado') return { label: 'Convidado', tone: 'info' };
    return { label: 'Ativo', tone: 'success' };
}

const SUPERVISOR_PROFILES = ['Administrator', 'AutonomousLawyer'];

/** Active members (other than `member`) whose profile may supervise. */
export function supervisorCandidates(member: MemberRow, team: MemberRow[], profiles: ProfileOption[]): MemberRow[] {
    return team.filter(
        (candidate) =>
            candidate.id !== member.id &&
            candidate.active &&
            !candidate.removed &&
            profiles.some(
                (profile) => profile.id === candidate.profile_id && SUPERVISOR_PROFILES.includes(profile.name),
            ),
    );
}

const keep = { preserveScroll: true } as const;

export function removeMember(member: MemberRow, done: VisitDone) {
    router.delete(`/adm/users/${member.id}`, { ...keep, ...done });
}

export function changeProfile(member: MemberRow, profileId: number) {
    router.patch(`/adm/users/${member.id}`, { profile_id: profileId, revision: member.revision }, keep);
}

export function suspendMember(member: MemberRow, reason: string, onSuccess: () => void, done: VisitDone) {
    const options = { ...keep, onSuccess, ...done };
    router.post(`/adm/users/${member.id}/suspender`, { revision: member.revision, reason }, options);
}

export function reactivateMember(member: MemberRow, done: VisitDone) {
    router.post(`/adm/users/${member.id}/reativar`, { revision: member.revision }, { ...keep, ...done });
}

export function resendInvite(member: MemberRow, done: VisitDone) {
    router.post(`/adm/users/${member.id}/convite/reenviar`, { revision: member.revision }, { ...keep, ...done });
}

export function cancelInvite(member: MemberRow, done: VisitDone) {
    router.delete(`/adm/users/${member.id}/convite`, {
        data: { revision: member.revision },
        ...keep,
        ...done,
    });
}

export function relaxSodRule(ruleKey: string, justification: string, onSuccess: () => void, done: VisitDone) {
    const options = { ...keep, onSuccess, ...done };
    router.post('/adm/users/sod-overrides', { rule_key: ruleKey, justification }, options);
}

export function restoreSodRule(ruleKey: string, done: VisitDone) {
    router.delete(`/adm/users/sod-overrides/${ruleKey}`, { ...keep, ...done });
}
