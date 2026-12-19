import { type InertiaFormProps, Link } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { collectionText as text } from '../../../i18n/finance-collection';
import {
    Button,
    buttonClasses,
    Card,
    FormField,
    Input,
    Select,
    Table,
    TableBody,
    TableCell,
    TableHead,
    TableHeaderCell,
    TableRow,
} from '../../ui';

export type IndexSeries = 'ipca' | 'taxa_legal';
export type IndexRow = { id: number; series: IndexSeries; month: string; rate_ppm: string };
export type IndexFormData = { id: number | null; series: IndexSeries; month: string; rate_ppm: string };
export type IndexForm = InertiaFormProps<IndexFormData>;

const tall = 'h-12 text-base';
const navLink = buttonClasses('secondary', 'lg');
const datePtBr = (value: string) => {
    const [year, month] = value.split('-');
    return `${month}/${year}`;
};

export function FinanceNav() {
    return (
        <nav aria-label="Navegação do Financeiro" className="flex flex-wrap gap-2">
            <Link className={navLink} href="/erp/financeiro">
                {text.backToFinance}
            </Link>
            <Link className={navLink} href="/erp/financeiro/fluxo-de-caixa">
                {text.cashFlow}
            </Link>
            <Link className={navLink} href="/erp/financeiro/inadimplencia">
                {text.aging}
            </Link>
        </nav>
    );
}

function IndexFields({ form }: { form: IndexForm }) {
    return (
        <>
            <FormField label={text.series} id="index-series">
                <Select
                    className={tall}
                    value={form.data.series}
                    onChange={(e) => form.setData('series', e.target.value as IndexSeries)}
                >
                    <option value="ipca">{text.ipca}</option>
                    <option value="taxa_legal">{text.legalRate}</option>
                </Select>
            </FormField>
            <FormField label={text.indexMonth} id="index-month">
                <Input
                    type="month"
                    required
                    className={tall}
                    value={form.data.month}
                    onChange={(e) => form.setData('month', e.target.value)}
                />
            </FormField>
            <FormField label={text.ratePpm} id="index-rate">
                <Input
                    type="text"
                    inputMode="numeric"
                    pattern="-?[0-9]+"
                    required
                    className={tall}
                    value={form.data.rate_ppm}
                    onChange={(e) => form.setData('rate_ppm', e.target.value)}
                />
            </FormField>
        </>
    );
}

export function IndexEditor({ form, onSubmit }: { form: IndexForm; onSubmit: (event: FormEvent) => void }) {
    return (
        <Card>
            <form onSubmit={onSubmit} aria-label={text.indices} className="grid gap-4 p-4 sm:grid-cols-2">
                <h2 className="font-serif text-xl text-foreground sm:col-span-2">
                    {form.data.id ? text.edit : text.save}
                </h2>
                <IndexFields form={form} />
                <div className="flex flex-wrap items-end gap-2">
                    <Button type="submit" variant="secondary" size="lg" disabled={form.processing}>
                        {text.save}
                    </Button>
                    {form.data.id && (
                        <Button variant="secondary" size="lg" onClick={() => form.reset()}>
                            Cancelar edição
                        </Button>
                    )}
                </div>
                {Object.values(form.errors).length > 0 && (
                    <p role="alert" className="text-sm text-danger sm:col-span-2">
                        Confira os valores e tente novamente.
                    </p>
                )}
            </form>
        </Card>
    );
}

function IndexTableRow({ row, form, canManage }: { row: IndexRow; form: IndexForm; canManage: boolean }) {
    const edit = () =>
        form.setData({ id: row.id, series: row.series, month: row.month.slice(0, 7), rate_ppm: row.rate_ppm });
    return (
        <TableRow>
            <th scope="row" className="px-4 py-3 text-left font-medium">
                {row.series === 'ipca' ? text.ipca : text.legalRate}
            </th>
            <TableCell className="tabular-nums">{datePtBr(row.month)}</TableCell>
            <TableCell className="tabular-nums">{row.rate_ppm}</TableCell>
            {canManage && (
                <TableCell>
                    <Button variant="secondary" size="lg" onClick={edit}>
                        {text.edit}
                    </Button>
                </TableCell>
            )}
        </TableRow>
    );
}

export function IndicesTable({
    indices,
    form,
    canManage,
}: {
    indices: IndexRow[];
    form: IndexForm;
    canManage: boolean;
}) {
    return (
        <Table
            caption="Série mensal, mês e valor armazenado em partes por milhão."
            captionHidden
            aria-label="Tabela de índices econômicos"
            className="min-w-[620px]"
        >
            <TableHead>
                <tr>
                    <TableHeaderCell>{text.series}</TableHeaderCell>
                    <TableHeaderCell>{text.indexMonth}</TableHeaderCell>
                    <TableHeaderCell>{text.ratePpmShort}</TableHeaderCell>
                    {canManage && <TableHeaderCell>{text.action}</TableHeaderCell>}
                </tr>
            </TableHead>
            <TableBody>
                {indices.map((row) => (
                    <IndexTableRow key={row.id} row={row} form={form} canManage={canManage} />
                ))}
            </TableBody>
        </Table>
    );
}
