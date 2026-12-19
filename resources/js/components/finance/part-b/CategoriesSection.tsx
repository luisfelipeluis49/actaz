import { type InertiaFormProps, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { financeText as text } from '../../../i18n/finance';
import {
    Badge,
    Button,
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
import { formGrid, formHeading } from './AccountsSection';
import type { LedgerCategory } from './ledger-types';

type EditorForm = InertiaFormProps<{ name: string; active: boolean; nature: string }>;

const natureOptions = Object.entries(text.natureLabels).map(([value, label]) => ({ value, label }));

export function ErrorFor({ id, error }: { id: string; error?: string }) {
    return error ? (
        <p id={id} role="alert" className="text-sm text-danger">
            {error}
        </p>
    ) : null;
}

function EditorControls({ form, category }: { form: EditorForm; category: LedgerCategory }) {
    return (
        <>
            <label htmlFor={`nome-categoria-${category.id}`} className="sr-only">
                {text.ui.renameCategory} {category.name}
            </label>
            <Input
                id={`nome-categoria-${category.id}`}
                className="min-w-32"
                maxLength={100}
                value={form.data.name}
                onChange={(event) => form.setData('name', event.target.value)}
                aria-invalid={Boolean(form.errors.name)}
                aria-describedby={form.errors.name ? `nome-categoria-error-${category.id}` : undefined}
            />
            <label htmlFor={`natureza-categoria-${category.id}`} className="sr-only">
                {text.ui.nature}
            </label>
            <Select
                id={`natureza-categoria-${category.id}`}
                value={form.data.nature}
                onChange={(event) => form.setData('nature', event.target.value)}
                aria-invalid={Boolean(form.errors.nature)}
                aria-describedby={form.errors.nature ? `natureza-categoria-error-${category.id}` : undefined}
                options={natureOptions}
            />
        </>
    );
}

function CategoryEditor({ category }: { category: LedgerCategory }) {
    const form = useForm({ name: category.name, active: category.active, nature: category.nature });
    function submit(event: FormEvent) {
        event.preventDefault();
        form.patch(`/erp/financeiro/categorias/${category.id}`);
    }
    return (
        <form onSubmit={submit} className="flex min-w-[360px] flex-wrap items-center gap-2">
            <EditorControls form={form} category={category} />
            <label className="flex items-center gap-1 text-xs text-foreground">
                <input
                    type="checkbox"
                    className="ax-focus-ring size-4 accent-primary"
                    checked={form.data.active}
                    onChange={(event) => form.setData('active', event.target.checked)}
                />
                {text.ui.markActive}
            </label>
            <Button type="submit" variant="secondary" size="sm" disabled={form.processing}>
                {text.ui.saveCategory}
            </Button>
            <ErrorFor id={`nome-categoria-error-${category.id}`} error={form.errors.name} />
            <ErrorFor id={`natureza-categoria-error-${category.id}`} error={form.errors.nature} />
        </form>
    );
}

function CategoriesTable({ categories, canManage }: { categories: LedgerCategory[]; canManage: boolean }) {
    const headers = [text.ui.category, text.ui.code, text.ui.nature, text.ui.status, text.ui.action];
    return (
        <Table
            caption={text.ui.categoriesCaption}
            captionHidden
            aria-label={text.ui.categoriesTable}
            wrapperClassName="contain-paint"
            className="min-w-[820px]"
        >
            <TableHead>
                <tr>
                    {headers.map((label) => (
                        <TableHeaderCell key={label}>{label}</TableHeaderCell>
                    ))}
                </tr>
            </TableHead>
            <TableBody>
                {categories.map((category) => (
                    <TableRow key={category.id}>
                        <th scope="row" className="px-4 py-3 text-left align-top font-medium">
                            {category.name}
                        </th>
                        <TableCell className="font-mono text-xs">{category.code}</TableCell>
                        <TableCell>{text.natureLabels[category.nature]}</TableCell>
                        <TableCell>
                            <Badge tone={category.active ? 'success' : 'neutral'}>
                                {category.active ? text.ui.active : text.ui.inactive}
                            </Badge>
                        </TableCell>
                        <TableCell>{canManage && <CategoryEditor category={category} />}</TableCell>
                    </TableRow>
                ))}
            </TableBody>
        </Table>
    );
}

function NewCategoryForm() {
    const form = useForm({ code: '', name: '', nature: 'receita' });
    function submit(event: FormEvent) {
        event.preventDefault();
        form.post('/erp/financeiro/categorias');
    }
    return (
        <Card>
            <form onSubmit={submit} className={formGrid}>
                <h3 className={formHeading}>{text.ui.newCategory}</h3>
                <FormField
                    label={text.ui.stableCode}
                    id="codigo-estavel"
                    hint={text.ui.codeHelp}
                    error={form.errors.code}
                >
                    <Input value={form.data.code} onChange={(e) => form.setData('code', e.target.value)} />
                </FormField>
                <FormField label={text.ui.name} id="nome-categoria" error={form.errors.name}>
                    <Input value={form.data.name} onChange={(e) => form.setData('name', e.target.value)} />
                </FormField>
                <FormField label={text.ui.nature} id="natureza" error={form.errors.nature}>
                    <Select
                        value={form.data.nature}
                        onChange={(e) => form.setData('nature', e.target.value)}
                        options={natureOptions}
                    />
                </FormField>
                <div className="flex items-end">
                    <Button type="submit" disabled={form.processing}>
                        {text.ui.newCategory}
                    </Button>
                </div>
            </form>
        </Card>
    );
}

export function CategoriesSection({ categories, canManage }: { categories: LedgerCategory[]; canManage: boolean }) {
    return (
        <section aria-labelledby="categories-title" className="space-y-4">
            <h2 id="categories-title" className="font-serif text-xl text-foreground">
                {text.categories}
            </h2>
            <CategoriesTable categories={categories} canManage={canManage} />
            {canManage && <NewCategoryForm />}
        </section>
    );
}
