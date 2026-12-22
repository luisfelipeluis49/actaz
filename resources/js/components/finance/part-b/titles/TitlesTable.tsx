import { Fragment, useState } from 'react';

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
import { type FinanceTitle, isOpen, type Settlement } from '../titles-types';
import { SettlementHistory, useReversal } from './SettlementHistory';

/** What the person asked to do with a title: each one is a dialog. */
export type TitleTask = 'settle' | 'charges' | 'reminders' | 'cancel';

export type TitlesTableProps = {
    titles: FinanceTitle[];
    settlements: Settlement[];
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

function Name({ title }: { title: FinanceTitle }) {
    const context = [title.contact_name, title.document_number && `Doc. ${title.document_number}`].filter(Boolean);
    return (
        <NameCell>
            <p className="truncate font-medium" title={title.description}>
                {title.description}
            </p>
            <p className="mt-0.5 truncate text-xs text-foreground-muted">
                {context.join(' · ')}
                {title.case_reference && context.length > 0 && ' · '}
                <CaseReference text={title.case_reference} />
            </p>
        </NameCell>
    );
}

type RowProps = Omit<TitlesTableProps, 'titles' | 'settlements'> & {
    title: FinanceTitle;
    settlements: Settlement[];
    opened: boolean;
    onToggle: () => void;
};

/** Everything that is not the usual next step. */
function RowMenu({ title, settlements, opened, canManage, onTask, onToggle }: RowProps) {
    const reverse = useReversal();
    const active = settlements.filter((settlement) => !settlement.reversed);
    const receivable = canManage && title.kind === 'receber';
    /* With several payments the history says which one to undo. */
    const undo = () => (active.length === 1 ? void reverse(active[0]) : !opened && onToggle());
    return (
        <Menu
            label={`Ações de ${title.description}`}
            items={[
                receivable &&
                    isOpen(title) && {
                        label: 'Gerar boleto ou PIX',
                        href: `/erp/financeiro/cobrancas?title_id=${title.id}`,
                    },
                receivable && { label: 'Juros e multa', onSelect: () => onTask('charges', title) },
                receivable && { label: 'Lembretes', onSelect: () => onTask('reminders', title) },
                settlements.length > 0 && {
                    label: opened ? 'Ocultar histórico de baixas' : 'Histórico de baixas',
                    onSelect: onToggle,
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

function Amount({ title }: { title: FinanceTitle }) {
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
        </TableCell>
    );
}

function TitleRow(props: RowProps) {
    const { title, today, canManage, onTask } = props;
    const { label, tone } = stateOf(title, today);
    return (
        <TableRow>
            <TableCell className="pr-0">
                <DateBlock date={title.due_on} tone={dueTone(title, today)} />
            </TableCell>
            <Name title={title} />
            <TableCell className="max-w-36 truncate text-foreground-muted 2xl:max-w-52" title={title.category_name}>
                {title.category_name}
            </TableCell>
            <Amount title={title} />
            <TableCell>
                <Badge tone={tone}>{label}</Badge>
            </TableCell>
            <TableCell className="py-2">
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
            </TableCell>
        </TableRow>
    );
}

const HEADERS = [
    ['Vence', 'pr-0'],
    ['Título', ''],
    ['Categoria', ''],
    ['Valor', 'text-right'],
    ['Situação', ''],
];

export function TitlesTable({ titles, settlements, ...shared }: TitlesTableProps) {
    const [opened, setOpened] = useState<number | null>(null);
    return (
        <Table caption="Títulos, com vencimento, valor e situação" captionHidden>
            <TableHead>
                <tr>
                    {HEADERS.map(([label, look]) => (
                        <TableHeaderCell key={label} className={look}>
                            {label}
                        </TableHeaderCell>
                    ))}
                    <TableHeaderCell>
                        <span className="sr-only">Ações</span>
                    </TableHeaderCell>
                </tr>
            </TableHead>
            <TableBody>
                {titles.map((title) => {
                    const own = settlements.filter((settlement) => settlement.title_id === title.id);
                    const isOpened = opened === title.id && own.length > 0;
                    const toggle = () => setOpened(isOpened ? null : title.id);
                    const row = { ...shared, title, settlements: own, opened: isOpened, onToggle: toggle };
                    return (
                        <Fragment key={title.id}>
                            <TitleRow {...row} />
                            {isOpened && (
                                <tr>
                                    <td colSpan={HEADERS.length + 1} className="bg-surface-subtle px-5 py-4">
                                        <SettlementHistory settlements={own} canManage={shared.canManage} />
                                    </td>
                                </tr>
                            )}
                        </Fragment>
                    );
                })}
            </TableBody>
        </Table>
    );
}
