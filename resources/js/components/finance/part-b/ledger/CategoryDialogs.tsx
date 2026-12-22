import { useForm } from '@inertiajs/react';

import { financeText as text } from '../../../../i18n/finance';
import { FormField, Input, Select } from '../../../ui';
import { bind } from '../forms/bind';
import { FormDialog, WIDE } from '../forms/FormDialog';
import { MoreOptions } from '../forms/MoreOptions';
import { LEDGER_URL, type LedgerCategory } from '../ledger-types';

const NATURES = Object.entries(text.natureLabels).map(([value, label]) => ({ value, label }));

/** The code the exports carry, made from the name: "Honorários de êxito" → `honorarios_de_exito`. */
export function codeOf(name: string): string {
    const plain = name
        .normalize('NFD')
        .replace(/\p{Diacritic}/gu, '')
        .toLowerCase();
    return plain
        .replace(/[^a-z0-9]+/g, '_')
        .slice(0, 80)
        .replace(/^_+|_+$/g, '');
}

type DialogProps = { onClose: () => void; onSaved: () => void };

export function NewCategoryDialog({ onClose, onSaved }: DialogProps) {
    const form = useForm({ code: '', name: '', nature: 'receita' });
    const { data, errors } = form;
    const submit = () => {
        form.transform((typed) => ({ ...typed, code: typed.code || codeOf(typed.name) }));
        form.post(`${LEDGER_URL}/categorias`, { preserveScroll: true, onSuccess: onSaved });
    };
    return (
        <FormDialog
            title="Nova categoria"
            form={form}
            onSubmit={submit}
            onClose={onClose}
            submitLabel="Criar categoria"
        >
            <FormField label="Nome" error={errors.name}>
                <Input maxLength={100} {...bind(form, 'name')} required />
            </FormField>
            <FormField label="Natureza" error={errors.nature}>
                <Select {...bind(form, 'nature')} options={NATURES} />
            </FormField>
            <MoreOptions fields={['code']} errors={errors} summary="Código na exportação do Livro-Caixa">
                <FormField label="Código" hint={text.ui.codeHelp} error={errors.code} className={WIDE}>
                    <Input
                        maxLength={80}
                        pattern="[a-z0-9_]+"
                        placeholder={codeOf(data.name)}
                        className="font-mono text-sm"
                        {...bind(form, 'code')}
                    />
                </FormField>
            </MoreOptions>
        </FormDialog>
    );
}

export function EditCategoryDialog({ category, onClose, onSaved }: DialogProps & { category: LedgerCategory }) {
    const { name, nature, active, code } = category;
    const form = useForm({ name, active, nature });
    const submit = () =>
        form.patch(`${LEDGER_URL}/categorias/${category.id}`, { preserveScroll: true, onSuccess: onSaved });
    return (
        <FormDialog
            title="Editar categoria"
            description={
                <>
                    Código na exportação: <span className="font-mono">{code}</span>
                </>
            }
            form={form}
            onSubmit={submit}
            onClose={onClose}
            submitLabel="Salvar categoria"
        >
            <FormField label="Nome" error={form.errors.name}>
                <Input
                    maxLength={100}
                    value={form.data.name}
                    onChange={(event) => form.setData('name', event.target.value)}
                    required
                />
            </FormField>
            <FormField label="Natureza" error={form.errors.nature}>
                <Select
                    value={form.data.nature}
                    onChange={(event) => form.setData('nature', event.target.value)}
                    options={NATURES}
                />
            </FormField>
        </FormDialog>
    );
}
