import { Link, router } from '@inertiajs/react';

import { blockedWorkText as text } from '../../../i18n/blocked-work';
import { useSingleFlight } from '../../../lib/useSingleFlight';
import { Button, buttonClasses, Card, CardDescription, CardTitle, useConfirm, useToast } from '../../ui';
import { shortDate } from './dates';
import { type BlockedItem, groupBy, hours, money, type RestrictedBlocked, sumCents } from './invoicing-types';
import { UndoneRefundActions } from './UndoneRefund';

export type BlockedWorkProps = {
    rows: BlockedItem[];
    /** What sits on cases this person may not open: only counted and summed. */
    restricted: RestrictedBlocked | null;
    canMakeClient: boolean;
};

const listFormat = new Intl.ListFormat('pt-BR');

/** "3 atividades (4:30) e 1 despesa · R$ 1.200,00". */
function summaryOf(rows: BlockedItem[]): string {
    const time = rows.filter(({ kind }) => kind === 'tempo');
    const minutes = time.reduce((total, row) => total + (row.minutes ?? 0), 0);
    const count = (kind: BlockedItem['kind']) => rows.filter((row) => row.kind === kind).length;
    const parts = [
        time.length > 0 && text.activities(time.length, hours(minutes)),
        count('despesa') > 0 && text.expenses(count('despesa')),
        count('honorario') > 0 && text.fees(count('honorario')),
    ].filter((part) => part !== false);
    const total = sumCents(rows);
    const amount = money(total.toString());
    if (rows[0].missing !== 'fixo_ja_cobrado') return `${listFormat.format(parts)} · ${amount}`;
    // Nothing of it waits for an invoice: the cents are what was charged above the price.
    return total > 0n ? `${listFormat.format(parts)} · ${text.abovePrice(amount)}` : listFormat.format(parts);
}

function MakeClient({ id, name }: { id: number; name: string }) {
    const { run, sending } = useSingleFlight();
    const confirm = useConfirm();
    const { notify } = useToast();
    const failed = (errors: Record<string, string>) =>
        notify({ tone: 'danger', title: text.makeClientFailed, description: Object.values(errors).join(' ') });
    const ask = () =>
        confirm({
            title: text.makeClientTitle(name),
            description: text.makeClientDescription,
            confirmLabel: text.makeClient,
        });
    const make = (done: () => void) =>
        router.post(
            `/erp/crm/contatos/${id}/cliente`,
            {},
            { preserveScroll: true, preserveState: 'errors', onError: failed, onFinish: done },
        );
    return (
        <Button
            variant="secondary"
            disabled={sending}
            aria-label={text.makeClientOf(name)}
            onClick={() => void run(make, ask)}
        >
            {text.makeClient}
        </Button>
    );
}

/** The conflict check may refuse; what stops it is solved on the page of the contact. */
function LeadActions({ id, name }: { id: number; name: string }) {
    return (
        <div className="flex flex-wrap gap-2">
            <Link className={buttonClasses('ghost')} href={`/erp/crm/contacts/${id}`}>
                {text.openContact}
            </Link>
            <MakeClient id={id} name={name} />
        </div>
    );
}

type GroupProps = { rows: BlockedItem[]; canMakeClient: boolean };

/** The page of the case that solves each thing that can be missing. */
const casePages = {
    sem_contato: { said: text.noContact, page: 'editar', open: text.openCase },
    sem_comprovante: { said: text.noReceipt, page: 'despesas', open: text.openExpenses },
    sem_cobranca: { said: text.noPlan, page: 'honorarios', open: text.openFees },
    sem_resposta: { said: text.unanswered, page: 'honorarios', open: text.openFees },
    fora_do_periodo: { said: text.outOfPeriod, page: 'honorarios', open: text.openFees },
    parcelas_substituidas: { said: text.replaced, page: 'honorarios', open: text.openFees },
    fixo_sem_cobranca: { said: text.neverPlanned, page: 'honorarios', open: text.openFees },
    fixo_ja_cobrado: { said: text.usedUp, page: 'honorarios', open: text.openFees },
    abatimento_desfeito: { said: text.undone, page: 'honorarios', open: text.openFees },
    cobranca_diferente: { said: text.differentPlan, page: 'honorarios', open: text.openFees },
};

/** What the group lacks, and the way to solve it. */
function solutionOf({ rows, canMakeClient }: GroupProps) {
    const [{ missing, client_id: id, client_name: name, case_label: label, legal_case_id: caseId }] = rows;
    if (missing === 'contato_lead' && id !== null && name !== null) {
        return {
            title: name,
            missing: canMakeClient ? text.notClient : `${text.notClient} ${text.askForClient}`,
            action: canMakeClient && <LeadActions id={id} name={name} />,
        };
    }
    if (missing === 'reembolso_desfeito') {
        return {
            title: name === null ? label : `${name} · ${label}`,
            missing: text.undoneRefund(shortDate(rows[0].done_on)),
            action: <UndoneRefundActions expense={rows[0]} />,
        };
    }
    const { said, page, open } = casePages[missing === 'contato_lead' ? 'sem_contato' : missing];
    return {
        title: name === null ? label : `${name} · ${label}`,
        missing: said,
        action: (
            <Link className={buttonClasses('secondary')} href={`/erp/juridico/cases/${caseId}/${page}`}>
                {open}
            </Link>
        ),
    };
}

function Group(props: GroupProps) {
    const { title, missing, action } = solutionOf(props);
    return (
        <li className="flex flex-wrap items-center justify-between gap-3 border-t border-border py-3">
            <div className="min-w-0 text-sm">
                <h3 className="font-semibold break-words text-foreground">{title}</h3>
                <p className="tabular-nums">{summaryOf(props.rows)}</p>
                <p className="text-warning-emphasis">{missing}</p>
            </div>
            {action}
        </li>
    );
}

/** One group for each lead, whatever its cases, one for each undone refund, and one for each case with anything else. */
function groupKey({ id, missing, client_id: client, legal_case_id: caseId }: BlockedItem) {
    if (missing === 'reembolso_desfeito') return `refund-${id}`;
    return missing === 'contato_lead' ? `lead-${client}` : `${missing}-${caseId}`;
}

/** Approved work that is not in the queue, so that none of it is forgotten. */
export function BlockedWork({ rows, restricted, canMakeClient }: BlockedWorkProps) {
    if (rows.length === 0 && restricted === null) return null;
    return (
        <Card as="section" className="p-4 sm:p-6" aria-labelledby="blocked-title">
            <CardTitle as="h2" id="blocked-title">
                {text.title}
            </CardTitle>
            <CardDescription>{text.description}</CardDescription>
            <ul className="mt-4">
                {Object.entries(groupBy(rows, groupKey)).map(([key, own]) => (
                    <Group key={key} rows={own} canMakeClient={canMakeClient} />
                ))}
            </ul>
            {restricted && (
                <p className="border-t border-border pt-3 text-sm tabular-nums">
                    {text.restricted(restricted.count, money(restricted.amount_cents))}
                </p>
            )}
        </Card>
    );
}
