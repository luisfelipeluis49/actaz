import { router } from '@inertiajs/react';
import { type FormEvent, type ReactNode, useState } from 'react';

import { vencimentosStrings as t } from '../../../i18n/vencimentos';
import { Reveal } from '../../motion';
import { Button, Input } from '../../ui';
import type { ObligationRow } from './types';

type Panel = 'cancel' | 'renew' | 'snooze' | null;

function useRowActions() {
    const [open, setOpen] = useState<Panel>(null);
    const [reason, setReason] = useState('');
    const [nextDueOn, setNextDueOn] = useState('');
    const [until, setUntil] = useState('');
    const [error, setError] = useState<string | null>(null);
    const send = (url: string, data: Record<string, string>) => {
        setError(null);
        router.post(url, data, {
            preserveScroll: true,
            onSuccess: () => setOpen(null),
            onError: (errors) => setError(Object.values(errors).join(' ') || t.actions.reasonRequired),
        });
    };
    const toggle = (panel: Panel) => setOpen(open === panel ? null : panel);
    return { open, toggle, reason, setReason, nextDueOn, setNextDueOn, until, setUntil, error, send };
}

type Actions = ReturnType<typeof useRowActions>;

function InlineForm({ onSubmit, children }: { onSubmit: () => void; children: ReactNode }) {
    return (
        <form
            className="flex flex-wrap items-end gap-2"
            onSubmit={(event: FormEvent) => {
                event.preventDefault();
                onSubmit();
            }}
        >
            {children}
        </form>
    );
}

function InlineLabel({ text, children }: { text: string; children: ReactNode }) {
    return (
        <label className="flex flex-col gap-1 text-xs text-foreground">
            {text}
            {children}
        </label>
    );
}

function ReasonInput({ a }: { a: Actions }) {
    return (
        <InlineLabel text={t.actions.reason}>
            <Input required maxLength={255} value={a.reason} onChange={(e) => a.setReason(e.target.value)} />
        </InlineLabel>
    );
}

function RenewForm({ a, row, base }: { a: Actions; row: ObligationRow; base: string }) {
    const revision = String(row.revision);
    return (
        <InlineForm onSubmit={() => a.send(`${base}/acao`, { action: 'renovada', revision, next_due_on: a.nextDueOn })}>
            {row.recurrence_kind === 'none' && (
                <InlineLabel text={t.actions.nextDue}>
                    <Input type="date" required value={a.nextDueOn} onChange={(e) => a.setNextDueOn(e.target.value)} />
                    <span className="text-foreground-muted">{t.actions.nextDueHint}</span>
                </InlineLabel>
            )}
            <Button type="submit" size="sm" variant="secondary">
                {t.actions.save}
            </Button>
        </InlineForm>
    );
}

function CancelForm({ a, row, base }: { a: Actions; row: ObligationRow; base: string }) {
    const revision = String(row.revision);
    return (
        <InlineForm onSubmit={() => a.send(`${base}/acao`, { action: 'cancelada', revision, reason: a.reason })}>
            <ReasonInput a={a} />
            <Button type="submit" size="sm" variant="secondary">
                {t.actions.cancel}
            </Button>
        </InlineForm>
    );
}

function SnoozeForm({ a, row, base }: { a: Actions; row: ObligationRow; base: string }) {
    const revision = String(row.revision);
    return (
        <InlineForm onSubmit={() => a.send(`${base}/adiamento`, { revision, until: a.until, reason: a.reason })}>
            <InlineLabel text={t.actions.until}>
                <Input type="date" required value={a.until} onChange={(e) => a.setUntil(e.target.value)} />
            </InlineLabel>
            <ReasonInput a={a} />
            <Button type="submit" size="sm" variant="secondary">
                {t.actions.save}
            </Button>
        </InlineForm>
    );
}

function ActionButtons({ a, base, revision }: { a: Actions; base: string; revision: string }) {
    return (
        <div className="flex flex-wrap gap-2">
            <Button
                size="sm"
                variant="secondary"
                onClick={() => a.send(`${base}/acao`, { action: 'cumprida', revision })}
            >
                {t.actions.done}
            </Button>
            <Button size="sm" variant="secondary" aria-expanded={a.open === 'renew'} onClick={() => a.toggle('renew')}>
                {t.actions.renew}
            </Button>
            <Button
                size="sm"
                variant="secondary"
                aria-expanded={a.open === 'snooze'}
                onClick={() => a.toggle('snooze')}
            >
                {t.actions.snooze}
            </Button>
            <Button
                size="sm"
                variant="secondary"
                aria-expanded={a.open === 'cancel'}
                onClick={() => a.toggle('cancel')}
            >
                {t.actions.cancel}
            </Button>
        </div>
    );
}

/** Done, renew, snooze or cancel one obligation; each sends the row revision (optimistic concurrency). */
export function RowActions({ row }: { row: ObligationRow }) {
    const a = useRowActions();
    const base = `/erp/juridico/vencimentos/${row.id}`;
    return (
        <div className="flex flex-col gap-2">
            <ActionButtons a={a} base={base} revision={String(row.revision)} />
            {a.open === 'renew' && (
                <Reveal>
                    <RenewForm a={a} row={row} base={base} />
                </Reveal>
            )}
            {a.open === 'cancel' && (
                <Reveal>
                    <CancelForm a={a} row={row} base={base} />
                </Reveal>
            )}
            {a.open === 'snooze' && (
                <Reveal>
                    <SnoozeForm a={a} row={row} base={base} />
                </Reveal>
            )}
            {a.error && (
                <p role="alert" className="text-xs font-medium text-danger">
                    {a.error}
                </p>
            )}
        </div>
    );
}
