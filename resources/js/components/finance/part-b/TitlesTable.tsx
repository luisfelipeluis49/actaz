import { financeTitleText as titlesText } from '../../../i18n/finance';
import {
    Badge,
    type BadgeTone,
    Table,
    TableBody,
    TableCell,
    TableEmpty,
    TableHead,
    TableHeaderCell,
    TableRow,
} from '../../ui';
import { SettlementActions, type SettlementActionsProps } from './SettlementActions';
import { datePtBr, type FinanceTitle, money } from './titles-types';

type RowContext = Omit<SettlementActionsProps, 'title' | 'chargeConfig' | 'chargePreview'> & {
    chargeSettings: NonNullable<SettlementActionsProps['chargeConfig']>[];
    chargePreviews: NonNullable<SettlementActionsProps['chargePreview']>[];
};

const statusTone: Record<string, BadgeTone> = {
    aberto: 'info',
    parcial: 'warning',
    quitado: 'success',
    cancelado: 'neutral',
};

function TitleHeading({ title }: { title: FinanceTitle }) {
    return (
        <th scope="row" className="px-4 py-3 text-left align-top font-medium">
            <p>{title.description}</p>
            {title.document_number && (
                <p className="text-xs font-normal text-foreground-muted">
                    {titlesText.document}: {title.document_number}
                </p>
            )}
            {title.installment_index && (
                <p className="text-xs font-normal text-foreground-muted">
                    {titlesText.installment} {title.installment_index}/{title.installment_total}
                </p>
            )}
            {title.case_reference && (
                <p className="text-xs font-normal text-foreground-muted">{title.case_reference}</p>
            )}
        </th>
    );
}

function TitleRow({ title, context }: { title: FinanceTitle; context: RowContext }) {
    const { chargeSettings, chargePreviews, ...shared } = context;
    return (
        <TableRow>
            <TitleHeading title={title} />
            <TableCell className="tabular-nums">
                {datePtBr(title.due_on)}
                {title.overdue && <p className="font-medium text-danger">{titlesText.overdueStatus}</p>}
            </TableCell>
            <TableCell>
                {title.category_name}
                <p className="text-xs text-foreground-muted">{title.contact_name ?? ''}</p>
            </TableCell>
            <TableCell className="tabular-nums">
                {money(title.amount_cents)}
                <p className="text-xs text-foreground-muted">
                    {titlesText.balance}: {money(title.outstanding_cents)}
                </p>
            </TableCell>
            <TableCell>
                <Badge tone={statusTone[title.status] ?? 'neutral'}>
                    {titlesText.statusValues[title.status as keyof typeof titlesText.statusValues] ?? title.status}
                </Badge>
            </TableCell>
            <TableCell>
                <SettlementActions
                    {...shared}
                    title={title}
                    chargeConfig={chargeSettings.find((item) => item.title_id === title.id)}
                    chargePreview={chargePreviews.find((item) => item.title_id === title.id)}
                />
            </TableCell>
        </TableRow>
    );
}

export function TitlesTable({ titles, context }: { titles: FinanceTitle[]; context: RowContext }) {
    const headers = [
        titlesText.title,
        titlesText.dueDate,
        titlesText.categoryContact,
        titlesText.amountBalance,
        titlesText.status,
        titlesText.settlementsActions,
    ];
    return (
        <section aria-labelledby="titles-heading" className="space-y-3">
            <h2 id="titles-heading" className="font-serif text-xl text-foreground">
                {titlesText.titles}
            </h2>
            <Table
                caption={titlesText.titlesCaption}
                captionHidden
                aria-label={titlesText.titlesTable}
                className="min-w-[940px]"
            >
                <TableHead>
                    <tr>
                        {headers.map((label) => (
                            <TableHeaderCell key={label}>{label}</TableHeaderCell>
                        ))}
                    </tr>
                </TableHead>
                <TableBody>
                    {titles.length === 0 ? (
                        <TableEmpty colSpan={6}>{titlesText.noTitles}</TableEmpty>
                    ) : (
                        titles.map((title) => <TitleRow key={title.id} title={title} context={context} />)
                    )}
                </TableBody>
            </Table>
        </section>
    );
}
