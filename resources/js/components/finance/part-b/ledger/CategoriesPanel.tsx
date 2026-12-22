import { router } from '@inertiajs/react';

import { financeText as text } from '../../../../i18n/finance';
import { Badge, Menu, Table, TableBody, TableCell, TableHead, TableHeaderCell, TableRow, useToast } from '../../../ui';
import { LEDGER_URL, type LedgerCategory } from '../ledger-types';

/** Turns a category on or off for new entries; the ones it has stay as they are. */
function useSwitch() {
    const { notify } = useToast();
    return ({ id, name, nature, active }: LedgerCategory) =>
        router.patch(
            `${LEDGER_URL}/categorias/${id}`,
            { name, nature, active: !active },
            {
                preserveScroll: true,
                onError: (errors) => notify({ tone: 'danger', title: Object.values(errors).join(' ') }),
            },
        );
}

type CategoriesProps = { categories: LedgerCategory[]; canManage: boolean; onEdit: (id: number) => void };

function CategoryRow({
    category,
    canManage,
    onEdit,
}: Omit<CategoriesProps, 'categories'> & { category: LedgerCategory }) {
    const toggle = useSwitch();
    const { id, name, nature, active } = category;
    return (
        <TableRow className={active ? undefined : 'text-foreground-muted'}>
            <th scope="row" className="px-4 py-2 text-left align-middle font-medium">
                {name}
            </th>
            <TableCell className="py-2 text-foreground-muted">{text.natureLabels[nature] ?? nature}</TableCell>
            <TableCell className="py-2">
                <Badge tone={active ? 'success' : 'neutral'}>{active ? 'Ativa' : 'Inativa'}</Badge>
            </TableCell>
            <TableCell className="py-1 text-right">
                <Menu
                    label={`Ações de ${name}`}
                    items={[
                        canManage && { label: 'Editar', onSelect: () => onEdit(id) },
                        canManage && { label: active ? 'Desativar' : 'Ativar', onSelect: () => toggle(category) },
                    ]}
                />
            </TableCell>
        </TableRow>
    );
}

export function CategoriesPanel({ categories, ...actions }: CategoriesProps) {
    return (
        <Table caption="Categorias: natureza e situação" captionHidden>
            <TableHead>
                <tr>
                    <TableHeaderCell>Categoria</TableHeaderCell>
                    <TableHeaderCell>Natureza</TableHeaderCell>
                    <TableHeaderCell>Situação</TableHeaderCell>
                    <TableHeaderCell>
                        <span className="sr-only">Ações</span>
                    </TableHeaderCell>
                </tr>
            </TableHead>
            <TableBody>
                {categories.map((category) => (
                    <CategoryRow key={category.id} category={category} {...actions} />
                ))}
            </TableBody>
        </Table>
    );
}
