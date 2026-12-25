import { useForm } from '@inertiajs/react';

import { useUploadCheck } from '../../../../lib/useUploadCheck';
import { FormField, Input, Notice, Select, useToast } from '../../../ui';
import { shortDate } from '../dates';
import { bind } from '../forms/bind';
import { FileDrop } from '../forms/FileDrop';
import { FormDialog, WIDE } from '../forms/FormDialog';
import { staying } from '../forms/staying';
import { IncomeRefund } from '../IncomeRefund';
import { optionsOf, takesManualEntries, usualAccounts } from '../ledger-types';
import { money } from '../money';
import { distanceText, nameOf, RECONCILIATION_URL, type ReconciliationPage, type StatementLine } from './lines';
import type { LineTask } from './PendingTable';

export type OpenTask = { task: 'import' } | { task: LineTask; line: StatementLine } | null;

type ImportProps = { page: ReconciliationPage; onClose: () => void };

function useImport({ page, onClose }: ImportProps) {
    const { notify } = useToast();
    const accounts = usualAccounts(page.accounts);
    const onScreen = accounts.find(({ id, kind }) => id === page.selected_account_id && kind === 'banco');
    const form = useForm<{ account_id: string; statement: File | null }>({
        account_id: String((onScreen ?? accounts[0])?.id ?? ''),
        statement: null,
    });
    const check = useUploadCheck('bank_statement');
    const submit = () => {
        form.transform((data) => ({ ...data, account_id: Number(data.account_id) }));
        /* The answer is the page of the statement's account and months, which starts anew. */
        form.post(`${RECONCILIATION_URL}/importacoes`, {
            forceFormData: true,
            preserveState: 'errors',
            onHttpException: check.onHttpException,
            onSuccess: (answer) => {
                const result = answer?.props.status;
                const description = typeof result === 'string' ? result : undefined;
                notify({ tone: 'success', title: 'Extrato importado', description });
                onClose();
            },
        });
    };
    return { form, check, submit, accounts };
}

/** A refused CSV answers with one line for each fault. */
function faultsOf(text: string | undefined) {
    return text ? <span className="whitespace-pre-line">{text}</span> : undefined;
}

function ImportDialog(props: ImportProps) {
    const { form, check, submit, accounts } = useImport(props);
    return (
        <FormDialog
            title="Importar extrato"
            description="Linhas que já estão no sistema não entram de novo."
            form={form}
            onSubmit={submit}
            onClose={props.onClose}
            submitLabel="Importar extrato"
        >
            <FormField label="Conta" error={form.errors.account_id} className={WIDE}>
                <Select
                    {...bind({ data: form.data, setData: form.setData }, 'account_id')}
                    options={optionsOf(accounts)}
                    required
                />
            </FormField>
            <FormField
                label="Arquivo do banco"
                hint="No CSV, a primeira linha é data;descricao;valor e as outras são como 05/12/2026;Tarifa;-25,90."
                error={check.problem ?? faultsOf(form.errors.statement)}
                className={WIDE}
            >
                <FileDrop
                    name="statement"
                    accept=".ofx,.csv,.xml"
                    maxBytes={check.max}
                    file={form.data.statement}
                    onFile={(file) => form.setData('statement', file)}
                    invitation="Arraste o extrato para cá ou escolha o arquivo"
                    hint="OFX ou CSV, até 2 MB"
                    required
                />
            </FormField>
        </FormDialog>
    );
}

type LineProps = { line: StatementLine; page: ReconciliationPage; onClose: () => void };

/** "R$ 25,90 que saíram em 05/12/2026: TARIFA BANCÁRIA". */
function aboutLine(line: StatementLine): string {
    const income = !line.amount_cents.startsWith('-');
    const moved = income ? 'que entraram' : 'que saíram';
    return `${money(line.amount_cents.replace('-', ''))} ${moved} em ${shortDate(line.posted_on)}: ${nameOf(line)}`;
}

/** Categories of the same nature come first: money that left is most often an expense. */
function categoriesFor(line: StatementLine, categories: ReconciliationPage['categories']) {
    const nature = line.amount_cents.startsWith('-') ? 'despesa' : 'receita';
    const usable = categories.filter(takesManualEntries);
    const isUsual = (category: { nature: string }) => category.nature === nature;
    return [...usable.filter(isUsual), ...usable.filter((category) => !isUsual(category))];
}

/** The same money must not be booked twice. */
function SameMoney({ line }: { line: StatementLine }) {
    if (line.suggestions.length === 0) return null;
    return (
        <Notice tone="warning" role="note" className={WIDE}>
            <p>
                {line.suggestions.length === 1
                    ? 'Já existe um lançamento com este valor.'
                    : 'Já existem lançamentos com este valor.'}{' '}
                Se for o mesmo dinheiro, cancele e concilie a linha com ele. Um novo lançamento contaria o valor duas
                vezes.
            </p>
            <ul className="mt-2 space-y-1">
                {line.suggestions.map((suggestion) => (
                    <li key={suggestion.entry_id}>
                        {suggestion.description} · {distanceText(suggestion, line)}
                    </li>
                ))}
            </ul>
        </Notice>
    );
}

function NewEntryDialog({ line, page, onClose }: LineProps) {
    const { notify } = useToast();
    const form = useForm({ category_id: '', income_refund: false });
    const submit = () => {
        form.transform((data) => ({ ...data, category_id: Number(data.category_id) }));
        const saved = () => {
            onClose();
            notify({ tone: 'success', title: 'Lançamento criado e linha conciliada' });
        };
        form.post(`${RECONCILIATION_URL}/linhas/${line.id}/lancamento`, staying(saved));
    };
    return (
        <FormDialog
            title="Criar lançamento"
            description={aboutLine(line)}
            form={form}
            onSubmit={submit}
            onClose={onClose}
            submitLabel="Criar e conciliar"
        >
            <SameMoney line={line} />
            <FormField label="Categoria" error={form.errors.category_id} className={WIDE}>
                <Select
                    {...bind(form, 'category_id')}
                    placeholder="Selecione"
                    options={optionsOf(categoriesFor(line, page.categories))}
                    required
                />
            </FormField>
            <IncomeRefund
                category={page.categories.find(({ id }) => String(id) === form.data.category_id)}
                direction={line.amount_cents.startsWith('-') ? 'saida' : 'entrada'}
                checked={form.data.income_refund}
                error={form.errors.income_refund}
                onChange={(refund) => form.setData('income_refund', refund)}
            />
        </FormDialog>
    );
}

function IgnoreDialog({ line, onClose }: LineProps) {
    const form = useForm({ reason: '' });
    return (
        <FormDialog
            title="Ignorar linha do extrato"
            description={aboutLine(line)}
            form={form}
            onSubmit={() => form.post(`${RECONCILIATION_URL}/linhas/${line.id}/ignorar`, staying(onClose))}
            onClose={onClose}
            submitLabel="Ignorar linha"
        >
            <FormField
                label="Motivo"
                hint="A linha sai das pendentes e pode voltar quando você quiser."
                error={form.errors.reason}
                className={WIDE}
            >
                <Input maxLength={160} placeholder="Aplicação automática do banco" {...bind(form, 'reason')} required />
            </FormField>
        </FormDialog>
    );
}

type DialogsProps = { open: OpenTask; page: ReconciliationPage; onClose: () => void };

/** The dialog the person asked for: one place for all of them. */
export function ReconciliationDialogs({ open, page, onClose }: DialogsProps) {
    if (!open) return null;
    if (open.task === 'import') return <ImportDialog page={page} onClose={onClose} />;
    const shared = { line: open.line, page, onClose };
    return open.task === 'entry' ? <NewEntryDialog {...shared} /> : <IgnoreDialog {...shared} />;
}
