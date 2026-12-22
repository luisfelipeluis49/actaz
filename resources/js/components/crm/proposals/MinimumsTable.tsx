import { router } from '@inertiajs/react';

import { practiceAreas } from '../../../i18n/crm';
import { minimumText as text } from '../../../i18n/proposals';
import { formatCurrencyBRL } from '../../../i18n/pt-BR';
import {
    EmptyState,
    FilterBar,
    FilterGroup,
    type Filters,
    FilterSearch,
    FilterSelect,
    Menu,
    normalizeSearch,
    Table,
    TableBody,
    TableCell,
    TableHead,
    TableHeaderCell,
    TableRow,
    useConfirm,
} from '../../ui';
import { type Minimum, minimumPath } from './types';

export const MINIMUM_FILTERS = ['q', 'uf', 'area'];

const areas = Object.entries(practiceAreas).map(([value, label]) => ({ value, label }));
const areaName = (area: string | null) => (area ? practiceAreas[area as keyof typeof practiceAreas] : text.allAreas);

function filterMinimums(minimums: Minimum[], { q, uf, area }: Record<string, string>) {
    const wanted = normalizeSearch(q);
    return minimums.filter(
        (row) =>
            (!uf || row.uf === uf) &&
            (!area || row.practice_area === null || row.practice_area === area) &&
            normalizeSearch(row.service).includes(wanted),
    );
}

function useRemoval() {
    const confirm = useConfirm();
    return async ({ id, service }: Minimum) => {
        const question = { title: text.removeTitle(service), description: text.removeNote, confirmLabel: text.remove };
        if (await confirm({ ...question, tone: 'danger' }))
            router.delete(`${minimumPath}/${id}`, { preserveScroll: true, preserveState: true });
    };
}

type RowProps = { minimum: Minimum; onEdit: (minimum: Minimum) => void; onRemove: (minimum: Minimum) => void };

function MinimumRow({ minimum, onEdit, onRemove }: RowProps) {
    const { service, uf, practice_area, minimum_cents } = minimum;
    return (
        <TableRow>
            <th scope="row" className="px-4 py-3 text-left font-normal">
                <button
                    type="button"
                    onClick={() => onEdit(minimum)}
                    className="ax-focus-ring cursor-pointer rounded-sm text-left font-medium [overflow-wrap:anywhere] text-foreground hover:underline"
                >
                    {service}
                </button>
                <span className="mt-0.5 block text-xs text-foreground-muted">{areaName(practice_area)}</span>
            </th>
            <TableCell className="text-foreground-muted">{uf}</TableCell>
            <TableCell className="text-right tabular-nums">{formatCurrencyBRL(minimum_cents)}</TableCell>
            <TableCell className="text-right">
                <Menu
                    label={text.actions(service)}
                    items={[
                        { label: text.edit, onSelect: () => onEdit(minimum) },
                        { label: text.remove, onSelect: () => onRemove(minimum), tone: 'danger' },
                    ]}
                />
            </TableCell>
        </TableRow>
    );
}

type TableProps = { minimums: Minimum[]; filters: Filters; onEdit: (minimum: Minimum) => void };

/** The services and their minimum fees; only the states in use can be filtered by. */
export function MinimumsTable({ minimums, filters, onEdit }: TableProps) {
    const remove = useRemoval();
    const rows = filterMinimums(minimums, filters.values);
    const states = [...new Set(minimums.map(({ uf }) => uf))].map((uf) => ({ value: uf, label: uf }));
    return (
        <div className="space-y-4">
            <FilterBar label={text.filters} filters={filters} summary={filters.active && text.results(rows.length)}>
                <FilterSearch name="q" label={text.search} placeholder={text.search} />
                <FilterGroup>
                    <FilterSelect name="uf" label={text.uf} empty={text.allUfs} options={states} />
                    <FilterSelect name="area" label={text.area} empty={text.anyArea} options={areas} />
                </FilterGroup>
            </FilterBar>
            {rows.length === 0 ? (
                <EmptyState title={text.noMatch}>{text.noMatchHint}</EmptyState>
            ) : (
                <Table caption={text.caption} captionHidden>
                    <TableHead>
                        <tr>
                            <TableHeaderCell>{text.service}</TableHeaderCell>
                            <TableHeaderCell className="w-28">{text.uf}</TableHeaderCell>
                            <TableHeaderCell className="w-48 text-right">{text.minimum}</TableHeaderCell>
                            <TableHeaderCell className="w-16">
                                <span className="sr-only">{text.actionsColumn}</span>
                            </TableHeaderCell>
                        </tr>
                    </TableHead>
                    <TableBody>
                        {rows.map((minimum) => (
                            <MinimumRow key={minimum.id} minimum={minimum} onEdit={onEdit} onRemove={remove} />
                        ))}
                    </TableBody>
                </Table>
            )}
        </div>
    );
}
