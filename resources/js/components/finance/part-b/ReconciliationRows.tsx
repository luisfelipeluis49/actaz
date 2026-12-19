import { router, useForm } from '@inertiajs/react';
import type { FormEvent, ReactNode } from 'react';

import { formatFinanceCents } from '../../../i18n/finance-money';
import { reconciliationText as text } from '../../../i18n/finance-reconciliation';
import {
    Button,
    FormField,
    Input,
    Select,
    Table,
    TableBody,
    TableCell,
    TableEmpty,
    TableHead,
    TableHeaderCell,
    TableRow,
} from '../../ui';
import { brDate, type Category, type StatementLine } from './reconciliation-types';

function ReadOnlySuggestions({ line }: { line: StatementLine }) {
    return (
        <ul className="space-y-2">
            {line.suggestions.map((suggestion) => (
                <li key={suggestion.entry_id}>
                    <span className="font-medium">{suggestion.description}</span>
                    {suggestion.case_reference && <span> · {suggestion.case_reference}</span>}
                    <span>
                        {' '}
                        · #{suggestion.entry_id} · {brDate(suggestion.occurred_on)}
                    </span>
                </li>
            ))}
        </ul>
    );
}

function MatchForm({ line }: { line: StatementLine }) {
    const match = useForm({ entry_id: line.suggestions[0]?.entry_id ?? 0 });
    function confirm(event: FormEvent) {
        event.preventDefault();
        match.post(`/erp/financeiro/conciliacao/linhas/${line.id}/conciliar`);
    }
    return (
        <form aria-label={`${text.match}: ${line.memo || line.id}`} onSubmit={confirm} className="grid gap-2">
            <FormField label={text.suggestions} id={`match-${line.id}`}>
                <Select
                    required
                    value={match.data.entry_id}
                    onChange={(event) => match.setData('entry_id', Number(event.target.value))}
                >
                    {line.suggestions.map((suggestion) => (
                        <option key={suggestion.entry_id} value={suggestion.entry_id}>
                            #{suggestion.entry_id} · {brDate(suggestion.occurred_on)} ·{' '}
                            {formatFinanceCents(suggestion.amount_cents)} · {suggestion.date_distance} dia(s)
                        </option>
                    ))}
                </Select>
            </FormField>
            <Button type="submit" variant="secondary" disabled={match.processing}>
                {text.match}
            </Button>
        </form>
    );
}

function CreateEntryForm({ line, categories }: { line: StatementLine; categories: Category[] }) {
    const activeCategories = categories.filter((category) => category.active);
    const create = useForm({ category_id: activeCategories[0]?.id ?? 0 });
    function createEntry(event: FormEvent) {
        event.preventDefault();
        create.post(`/erp/financeiro/conciliacao/linhas/${line.id}/lancamento`);
    }
    return (
        <form aria-label={`${text.createEntry}: ${line.memo || line.id}`} onSubmit={createEntry} className="grid gap-2">
            <FormField label={text.category} id={`category-${line.id}`}>
                <Select
                    required
                    value={create.data.category_id}
                    onChange={(event) => create.setData('category_id', Number(event.target.value))}
                    options={activeCategories.map((category) => ({ value: String(category.id), label: category.name }))}
                />
            </FormField>
            <Button type="submit" variant="secondary" disabled={create.processing || activeCategories.length === 0}>
                {text.createEntry}
            </Button>
        </form>
    );
}

function IgnoreForm({ line }: { line: StatementLine }) {
    const ignore = useForm({ reason: '' });
    function ignoreLine(event: FormEvent) {
        event.preventDefault();
        ignore.post(`/erp/financeiro/conciliacao/linhas/${line.id}/ignorar`);
    }
    return (
        <form aria-label={`${text.ignore}: ${line.memo || line.id}`} onSubmit={ignoreLine} className="mt-3 grid gap-2">
            <FormField label={text.ignoreReason} id={`reason-${line.id}`} error={ignore.errors.reason}>
                <Input
                    maxLength={160}
                    required
                    value={ignore.data.reason}
                    onChange={(event) => ignore.setData('reason', event.target.value)}
                />
            </FormField>
            <Button type="submit" variant="secondary" disabled={ignore.processing}>
                {text.ignore}
            </Button>
        </form>
    );
}

function SuggestionCell({ line, canManage }: { line: StatementLine; canManage: boolean }) {
    if (!canManage) return <ReadOnlySuggestions line={line} />;
    if (line.suggestions.length === 0) return <p>{text.noSuggestions}</p>;
    return <MatchForm line={line} />;
}

function PendingRow({
    line,
    categories,
    canManage,
}: {
    line: StatementLine;
    categories: Category[];
    canManage: boolean;
}) {
    return (
        <TableRow>
            <TableCell className="whitespace-nowrap tabular-nums">{brDate(line.posted_on)}</TableCell>
            <TableCell className="max-w-72">{line.memo || '—'}</TableCell>
            <TableCell className="whitespace-nowrap tabular-nums">{formatFinanceCents(line.amount_cents)}</TableCell>
            <TableCell className="min-w-64">
                <SuggestionCell line={line} canManage={canManage} />
            </TableCell>
            <TableCell className="min-w-64">
                {canManage && (
                    <>
                        <CreateEntryForm line={line} categories={categories} />
                        <IgnoreForm line={line} />
                    </>
                )}
            </TableCell>
        </TableRow>
    );
}

function LinesTable({ caption, headers, children }: { caption: string; headers: string[]; children: ReactNode }) {
    return (
        <Table caption={caption} captionHidden className="min-w-[760px]">
            <TableHead>
                <tr>
                    {headers.map((label) => (
                        <TableHeaderCell key={label}>{label}</TableHeaderCell>
                    ))}
                </tr>
            </TableHead>
            <TableBody>{children}</TableBody>
        </Table>
    );
}

export function PendingTable({
    lines,
    categories,
    canManage,
}: {
    lines: StatementLine[];
    categories: Category[];
    canManage: boolean;
}) {
    return (
        <LinesTable
            caption={text.pending}
            headers={[text.date, text.memo, text.amount, text.suggestions, text.actions]}
        >
            {lines.length === 0 ? (
                <TableEmpty colSpan={5}>{text.noLines}</TableEmpty>
            ) : (
                lines.map((line) => (
                    <PendingRow key={line.id} line={line} categories={categories} canManage={canManage} />
                ))
            )}
        </LinesTable>
    );
}

function MatchedEntry({ line, ignored }: { line: StatementLine; ignored: boolean }) {
    if (ignored) return <>{text.ignored}</>;
    return (
        <>
            {line.matched_entry_description || `#${line.matched_entry_id ?? ''}`}
            {line.matched_entry_case_reference && (
                <p className="text-xs text-foreground-muted">{line.matched_entry_case_reference}</p>
            )}
        </>
    );
}

function HistoryRow({ line, ignored, canManage }: { line: StatementLine; ignored: boolean; canManage: boolean }) {
    function undo(event: FormEvent) {
        event.preventDefault();
        router.post(`/erp/financeiro/conciliacao/linhas/${line.id}/${ignored ? 'reativar' : 'desfazer'}`);
    }
    return (
        <TableRow>
            <TableCell className="whitespace-nowrap tabular-nums">{brDate(line.posted_on)}</TableCell>
            <TableCell className="max-w-72">
                {line.memo || '—'}
                {ignored && line.ignored_reason && (
                    <p className="mt-1 text-xs text-foreground-muted">{line.ignored_reason}</p>
                )}
            </TableCell>
            <TableCell className="whitespace-nowrap tabular-nums">{formatFinanceCents(line.amount_cents)}</TableCell>
            <TableCell>
                <MatchedEntry line={line} ignored={ignored} />
            </TableCell>
            <TableCell>
                {canManage && (
                    <form onSubmit={undo}>
                        <Button type="submit" variant="secondary">
                            {ignored ? text.unignore : text.unmatch}
                        </Button>
                    </form>
                )}
            </TableCell>
        </TableRow>
    );
}

export function HistoryTable({
    lines,
    ignored,
    canManage,
}: {
    lines: StatementLine[];
    ignored: boolean;
    canManage: boolean;
}) {
    const caption = ignored ? text.ignored : text.reconciled;
    const headers = [text.date, text.memo, text.amount, ignored ? text.status : text.entry, text.actions];
    return (
        <LinesTable caption={caption} headers={headers}>
            {lines.length === 0 ? (
                <TableEmpty colSpan={5}>{text.noLines}</TableEmpty>
            ) : (
                lines.map((line) => <HistoryRow key={line.id} line={line} ignored={ignored} canManage={canManage} />)
            )}
        </LinesTable>
    );
}
