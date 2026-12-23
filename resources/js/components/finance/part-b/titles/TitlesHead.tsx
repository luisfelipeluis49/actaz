import { caseBillingText as billingText } from '../../../../i18n/caseBilling';
import { financeOverviewText } from '../../../../i18n/financeOverview';
import { SmoothHeight } from '../../../motion';
import {
    FilterBar,
    FilterDate,
    FilterGroup,
    type Filters,
    FilterSelect,
    FilterToggle,
    RecordPicker,
    SegmentedLinks,
    Stat,
    useFilters,
} from '../../../ui';
import { daysBetween, monthName } from '../dates';
import { isZero, money } from '../money';
import {
    type FinanceTitle,
    isOpen,
    type TitleCategory,
    type TitleFilters,
    type TitleKind,
    type TitleTotals,
} from '../titles-types';

export const TITLES_URL = '/erp/financeiro/titulos';

const titleCount = (count: number) => (count === 1 ? '1 título' : `${count} títulos`);

export function titlesSummary({ open_cents: open, overdue_cents: overdue }: TitleTotals): string {
    return `${money(open)} em aberto, ${isZero(overdue) ? 'nada vencido' : `${money(overdue)} vencidos`}`;
}

export function KindSwitch({ kind }: { kind: TitleKind }) {
    return (
        <SegmentedLinks
            name="finance-titles"
            label="Contas a pagar ou a receber"
            items={[
                { href: `${TITLES_URL}?kind=receber`, label: 'A receber', current: kind === 'receber' },
                { href: `${TITLES_URL}?kind=pagar`, label: 'A pagar', current: kind === 'pagar' },
            ]}
        />
    );
}

type TilesProps = { kind: TitleKind; totals: TitleTotals; titles: FinanceTitle[]; today: string };

export function TitlesTiles({ kind, totals, titles, today }: TilesProps) {
    const late = titles.filter((title) => title.overdue);
    const oldest = Math.max(0, ...late.map((title) => daysBetween(title.due_on, today)));
    const nothingLate = isZero(totals.overdue_cents);
    return (
        <section aria-label="Totais" className="grid gap-4 sm:grid-cols-3">
            <Stat label="Em aberto" value={money(totals.open_cents)} hint={titleCount(titles.filter(isOpen).length)} />
            <Stat
                label="Vencidos"
                value={money(totals.overdue_cents)}
                tone={nothingLate ? 'neutral' : 'danger'}
                href={nothingLate ? undefined : `${TITLES_URL}?kind=${kind}&overdue=true`}
                hint={
                    nothingLate
                        ? 'Tudo em dia'
                        : `${titleCount(late.length)}, o mais antigo há ${oldest === 1 ? '1 dia' : `${oldest} dias`}`
                }
            />
            <Stat
                label={kind === 'receber' ? 'Recebido no mês' : 'Pago no mês'}
                value={money(totals.paid_period_cents)}
                hint={`Baixas de ${monthName(today, today)}`}
            />
        </section>
    );
}

export function useTitleFilters(kind: TitleKind, current: TitleFilters): Filters {
    const { status, category_id, contact_id, legal_case_id, due_from, due_until, overdue, forecast } = current;
    const values = { status, category_id, contact_id, legal_case_id, due_from, due_until, overdue, forecast };
    return useFilters(TITLES_URL, values, { fixed: { kind } });
}

const STATUS = [
    { value: 'aberto', label: 'Em aberto' },
    { value: 'parcial', label: 'Pago em parte' },
    { value: 'quitado', label: 'Quitado' },
    { value: 'cancelado', label: 'Cancelado' },
];

type BarProps = { filters: Filters; categories: TitleCategory[]; titles: FinanceTitle[]; caseLabel: string | null };

/** What only a link switches on: each shows as a pressed filter, and pressing it takes it off. */
function LinkedFilters({ filters, caseLabel }: { filters: Filters; caseLabel: string | null }) {
    const { legal_case_id: chosenCase, forecast } = filters.values;
    return (
        <>
            {chosenCase && (
                <FilterToggle name="legal_case_id" value={chosenCase} label={billingText.caseFilter(caseLabel)} />
            )}
            {forecast && <FilterToggle name="forecast" label={financeOverviewText.forecastFilter} />}
        </>
    );
}

export function TitlesFilterBar({ filters, categories, titles, caseLabel }: BarProps) {
    const contact = filters.values.contact_id;
    const contactName = titles[0]?.contact_name;
    return (
        /* With several choices made, the bar takes a second line: the table slides down to make room. */
        <SmoothHeight className="[overflow-clip-margin:1.5rem]">
            <FilterBar label="Filtrar títulos" filters={filters} summary={titleCount(titles.length)}>
                <FilterGroup>
                    <FilterSelect name="status" label="Situação" empty="Todas" options={STATUS} />
                    <FilterSelect
                        name="category_id"
                        label="Categoria"
                        empty="Todas"
                        options={categories.map(({ id, name }) => ({ value: String(id), label: name }))}
                    />
                    <RecordPicker
                        kind="contact"
                        name="contact_id"
                        label="Contato"
                        value={contact}
                        onChange={(id) => filters.set('contact_id', id)}
                        initial={contact && contactName ? { id: Number(contact), label: contactName } : null}
                    />
                    <FilterDate name="due_from" label="Vence de" max={filters.values.due_until || undefined} />
                    <FilterDate name="due_until" label="até" min={filters.values.due_from || undefined} />
                </FilterGroup>
                <FilterToggle name="overdue" label="Só vencidos" />
                <LinkedFilters filters={filters} caseLabel={caseLabel} />
            </FilterBar>
            {/* Said to everyone who filters by case, so it tells nothing about this one. */}
            {filters.values.legal_case_id && (
                <p className="mt-2 text-xs text-foreground-muted">{billingText.caseFilterNote}</p>
            )}
        </SmoothHeight>
    );
}
