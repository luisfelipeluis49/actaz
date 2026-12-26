import { memoryPtBR as t } from '../../../../i18n/memory';

export interface MemoryRow {
    id: number;
    title: string;
    content: string;
    /** No key opens what is stored: the form shows an empty field and may leave it so. */
    title_unreadable?: boolean;
    content_unreadable?: boolean;
    scope: 'firm' | 'personal';
    status: string;
    proposed_by_agent: string | null;
    created_at: string;
    can_manage: boolean;
}

export const scopeLabel = (scope: string) => (scope === 'firm' ? t.scopeFirm : t.scopePersonal);

export const scopeOptions = [
    { value: 'firm', label: t.scopeFirm },
    { value: 'personal', label: t.scopePersonal },
];
