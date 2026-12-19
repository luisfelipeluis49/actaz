import { jurimetriaText as t } from '../../../../i18n/jurimetria';
import { Button, Card, FormField, Input, Select } from '../../../ui';
import type { JurimetriaForm } from './useJurimetriaForm';

export function JurimetriaFilterForm({
    state,
    members,
}: {
    state: JurimetriaForm;
    members: { id: number; name: string }[];
}) {
    const { form, fieldErrors, submit } = state;
    return (
        <Card className="p-4">
            <form onSubmit={submit} noValidate className="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
                <fieldset className="contents">
                    <legend className="sr-only">{t.filters}</legend>
                    <FormField id="juri-de" label={t.from} error={fieldErrors.de}>
                        <Input type="month" value={form.data.de} onChange={(e) => form.setData('de', e.target.value)} />
                    </FormField>
                    <FormField id="juri-ate" label={t.to} error={fieldErrors.ate}>
                        <Input
                            type="month"
                            value={form.data.ate}
                            onChange={(e) => form.setData('ate', e.target.value)}
                        />
                    </FormField>
                    <FormField id="juri-responsavel" label={t.responsible} error={fieldErrors.responsavel}>
                        <Select
                            value={form.data.responsavel}
                            onChange={(e) => form.setData('responsavel', e.target.value)}
                            placeholder={t.allMembers}
                            options={members.map((member) => ({ value: String(member.id), label: member.name }))}
                        />
                    </FormField>
                    <div className="flex items-end">
                        <Button type="submit">{t.apply}</Button>
                    </div>
                </fieldset>
            </form>
        </Card>
    );
}
