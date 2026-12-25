import { Fragment, type ReactNode, useState } from 'react';

import { collectionText } from '../../../../i18n/finance-collection';
import {
    Badge,
    type BadgeTone,
    Button,
    DateBlock,
    Menu,
    Table,
    TableBody,
    TableCell,
    TableHead,
    TableHeaderCell,
    TableRow,
} from '../../../ui';
import { CaseReference } from '../CaseReference';
import { daysBetween } from '../dates';
import { money } from '../money';
import { NameCell } from '../NameCell';
import { type FinanceTitle, isOpen, type Reminder, type Settlement } from '../titles-types';
import { ReminderStatusList } from './ReminderStatusList';
import { SettlementHistory, useReversal } from './SettlementHistory';

/** What the person asked to do with a title: each one is a dialog. */
export type TitleTask = 'settle' | 'charges' | 'reminders' | 'cancel';

export type TitlesTableProps = {
    titles: FinanceTitle[];
    settlements: Settlement[];
    reminders: Reminder[];
    today: string;
    canManage: boolean;
    onTask: (task: TitleTask, title: FinanceTitle) => void;
};

/** A due date this near asks for attention. */
const SOON_DAYS = 7;

const STATUS: Record<string, { label: string; tone: BadgeTone }> = {
    aberto: { label: 'Em aberto', tone: 'info' },
    parcial: { label: 'Pago em parte', tone: 'warning' },
    quitado: { label: 'Quitado', tone: 'success' },
    cancelado: { label: 'Cancelado', tone: 'neutral' },
};

function stateOf(title: FinanceTitle, today: string): { label: string; tone: BadgeTone } {
    if (!title.overdue) return STATUS[title.status] ?? { label: title.status, tone: 'neutral' };
    const days = daysBetween(title.due_on, today);
    return { label: `Vencido há ${days === 1 ? '1 dia' : `${days} dias`}`, tone: 'danger' };
}

function dueTone(title: FinanceTitle, today: string) {
    if (title.overdue) return 'danger';
    return isOpen(title) && daysBetween(today, title.due_on) <= SOON_DAYS ? 'warning' : 'neutral';
}

function Name({ title, state }: { title: FinanceTitle; state: ReturnType<typeof stateOf> }) {
    const context = [title.contact_name, title.document_number && `Doc. ${title.document_number}`].filter(Boolean);
    return (
        <NameCell narrow>
            <p className="truncate font-medium" title={title.description}>
                {title.description}
            </p>
            <p className="mt-0.5 truncate text-xs text-foreground-muted">
                {context.join(' · ')}
                {title.case_reference && context.length > 0 && ' · '}
                <CaseReference text={title.case_reference} />
            </p>
            {/* On a phone the category and the situation have no column of their own. */}
            <p className="truncate text-xs text-foreground-muted sm:hidden">{title.category_name}</p>
            <p className="mt-1 sm:hidden">
                <Badge tone={state.tone}>{state.label}</Badge>
            </p>
        </NameCell>
    );
}

type ExpandedPanel = { id: number; kind: 'settlements' | 'reminders' } | null;

type RowProps = Omit<TitlesTableProps, 'titles' | 'settlements' | 'reminders'> & {
    title: FinanceTitle;
    settlements: Settlement[];
    reminders: Reminder[];
    openedSettlements: boolean;
    openedReminders: boolean;
    onToggleSettlements: () => void;
    onToggleReminders: () => void;
};

function receivableItems(props: RowProps) {
    const { title, reminders, openedReminders, canManage, onTask, onToggleReminders } = props;
    const receivable = canManage && title.kind === 'receber';
    return [
        receivable &&
            isOpen(title) && {
                label: 'Gerar boleto ou PIX',
                href: `/erp/financeiro/cobrancas?title_id=${title.id}`,
            },
        receivable && { label: 'Juros e multa', onSelect: () => onTask('charges', title) },
        title.kind === 'receber' &&
            reminders.length > 0 && {
                label: openedReminders ? collectionText.reminderHideStatus : collectionText.reminderShowStatus,
                onSelect: onToggleReminders,
            },
        receivable && { label: collectionText.reminderConfigure, onSelect: () => onTask('reminders', title) },
    ];
}

/** Everything that is not the usual next step. */
function RowMenu(props: RowProps) {
    const { title, settlements, openedSettlements, canManage, onTask, onToggleSettlements } = props;
    const reverse = useReversal();
    const active = settlements.filter((settlement) => !settlement.reversed);
    /* With several payments the history says which one to undo. */
    const undo = () => (active.length === 1 ? void reverse(active[0]) : !openedSettlements && onToggleSettlements());
    return (
        <Menu
            label={`Ações de ${title.description}`}
            items={[
                ...receivableItems(props),
                settlements.length > 0 && {
                    label: openedSettlements ? 'Ocultar histórico de baixas' : 'Histórico de baixas',
                    onSelect: onToggleSettlements,
                },
                canManage && active.length > 0 && { label: 'Estornar baixa', separated: true, onSelect: undo },
                canManage &&
                    active.length === 0 &&
                    title.status !== 'cancelado' && {
                        label: 'Cancelar título',
                        tone: 'danger',
                        separated: true,
                        onSelect: () => onTask('cancel', title),
                    },
            ]}
        />
    );
}

function Amount({ title, children }: { title: FinanceTitle; children: ReactNode }) {
    const notes = [
        title.installment_index && `parcela ${title.installment_index} de ${title.installment_total}`,
        title.status === 'parcial' && `saldo ${money(title.outstanding_cents)}`,
    ].filter(Boolean);
    return (
        <TableCell className="text-right whitespace-nowrap tabular-nums">
            <p className="font-medium">{money(title.amount_cents)}</p>
            {notes.map((note) => (
                <p key={String(note)} className="mt-0.5 text-xs text-foreground-muted">
                    {note}
                </p>
            ))}
            {title.contributions_not_calculated && (
                <p className="mt-0.5 whitespace-normal text-xs text-warning-emphasis">
                    Retenção de PIS/COFINS/CSLL não calculada na fatura
                </p>
            )}
            {title.withholding_typed && (
                <p className="mt-0.5 whitespace-normal text-xs text-foreground-muted">
                    Já sem a retenção federal digitada à mão na fatura
                </p>
            )}
            {/* On a phone the actions stand under the amount, where no swipe is needed to reach them. */}
            <div className="mt-2 sm:hidden">{children}</div>
        </TableCell>
    );
}

/** The usual next step and, in the menu, the rest. */
function Actions(props: RowProps) {
    const { title, canManage, onTask } = props;
    return (
        <div className="flex items-center justify-end gap-1">
            {canManage && isOpen(title) && (
                <Button
                    size="sm"
                    variant="secondary"
                    aria-label={`${title.kind === 'receber' ? 'Receber' : 'Pagar'} ${title.description}`}
                    onClick={() => onTask('settle', title)}
                >
                    {title.kind === 'receber' ? 'Receber' : 'Pagar'}
                </Button>
            )}
            <RowMenu {...props} />
        </div>
    );
}

function TitleRow(props: RowProps) {
    const { title, today } = props;
    const state = stateOf(title, today);
    return (
        <TableRow>
            <TableCell className="pr-0">
                <DateBlock date={title.due_on} tone={dueTone(title, today)} />
            </TableCell>
            <Name title={title} state={state} />
            <TableCell
                className="max-w-36 truncate text-foreground-muted max-sm:hidden 2xl:max-w-52"
                title={title.category_name}
            >
                {title.category_name}
            </TableCell>
            <Amount title={title}>
                <Actions {...props} />
            </Amount>
            <TableCell className="max-sm:hidden">
                <Badge tone={state.tone}>{state.label}</Badge>
            </TableCell>
            <TableCell className="py-2 max-sm:hidden">
                <Actions {...props} />
            </TableCell>
        </TableRow>
    );
}

const HEADERS = [
    ['Vence', 'pr-0'],
    ['Título', ''],
    ['Categoria', 'max-sm:hidden'],
    ['Valor', 'text-right'],
    ['Situação', 'max-sm:hidden'],
];

function TitleGroup(row: RowProps) {
    return (
        <Fragment>
            <TitleRow {...row} />
            {row.openedSettlements && (
                <tr>
                    <td colSpan={HEADERS.length + 1} className="bg-surface-subtle px-5 py-4">
                        <SettlementHistory settlements={row.settlements} canManage={row.canManage} />
                    </td>
                </tr>
            )}
            {row.openedReminders && (
                <tr>
                    <td colSpan={HEADERS.length + 1} className="bg-surface-subtle px-5 py-4">
                        <ReminderStatusList reminders={row.reminders} />
                    </td>
                </tr>
            )}
        </Fragment>
    );
}

function buildGroupRow(
    title: FinanceTitle,
    settlements: Settlement[],
    reminders: Reminder[],
    opened: ExpandedPanel,
    toggle: (id: number, kind: 'settlements' | 'reminders') => void,
    shared: Omit<TitlesTableProps, 'titles' | 'settlements' | 'reminders'>,
): RowProps {
    const ownSettlements = settlements.filter((s) => s.title_id === title.id);
    const ownReminders = reminders.filter((r) => r.title_id === title.id);
    return {
        ...shared,
        title,
        settlements: ownSettlements,
        reminders: ownReminders,
        openedSettlements: opened?.id === title.id && opened.kind === 'settlements' && ownSettlements.length > 0,
        openedReminders: opened?.id === title.id && opened.kind === 'reminders' && ownReminders.length > 0,
        onToggleSettlements: () => toggle(title.id, 'settlements'),
        onToggleReminders: () => toggle(title.id, 'reminders'),
    };
}

export function TitlesTable({ titles, settlements, reminders, ...shared }: TitlesTableProps) {
    const [opened, setOpened] = useState<ExpandedPanel>(null);
    const toggle = (id: number, kind: 'settlements' | 'reminders') =>
        setOpened((cur) => (cur?.id === id && cur.kind === kind ? null : { id, kind }));
    return (
        <Table
            caption="Títulos, com vencimento, valor e situação"
            captionHidden
            className="max-sm:[&_td]:px-2 max-sm:[&_th]:px-2"
        >
            <TableHead>
                <tr>
                    {HEADERS.map(([label, look]) => (
                        <TableHeaderCell key={label} className={look}>
                            {label}
                        </TableHeaderCell>
                    ))}
                    <TableHeaderCell className="max-sm:hidden">
                        <span className="sr-only">Ações</span>
                    </TableHeaderCell>
                </tr>
            </TableHead>
            <TableBody>
                {titles.map((title) => (
                    <TitleGroup
                        key={title.id}
                        {...buildGroupRow(title, settlements, reminders, opened, toggle, shared)}
                    />
                ))}
            </TableBody>
        </Table>
    );
}
