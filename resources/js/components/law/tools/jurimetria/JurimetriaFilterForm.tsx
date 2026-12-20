import { clientPoloOptions } from '../../../../i18n/cases';
import { jurimetriaText as t } from '../../../../i18n/jurimetria';
import { Button, Card, FormField, Input, Select } from '../../../ui';
import type { JurimetriaForm } from './useJurimetriaForm';

type Members = { id: number; name: string }[];

function PeriodFields({ state }: { state: JurimetriaForm }) {
    const { form, fieldErrors } = state;
    return (
        <>
            <FormField id="juri-de" label={t.from} error={fieldErrors.de}>
                <Input type="month" value={form.data.de} onChange={(e) => form.setData('de', e.target.value)} />
            </FormField>
            <FormField id="juri-ate" label={t.to} error={fieldErrors.ate}>
                <Input type="month" value={form.data.ate} onChange={(e) => form.setData('ate', e.target.value)} />
            </FormField>
        </>
    );
}

function ScopeFields({
    state,
    members,
    clientPolos,
}: {
    state: JurimetriaForm;
    members: Members;
    clientPolos: string[];
}) {
    const { form, fieldErrors } = state;
    return (
        <>
            <FormField id="juri-responsavel" label={t.responsible} error={fieldErrors.responsavel}>
                <Select
                    value={form.data.responsavel}
                    onChange={(e) => form.setData('responsavel', e.target.value)}
                    placeholder={t.allMembers}
                    options={members.map((member) => ({ value: String(member.id), label: member.name }))}
                />
            </FormField>
            <FormField id="juri-polo" label={t.polo} error={fieldErrors.polo}>
                <Select
                    value={form.data.polo}
                    onChange={(e) => form.setData('polo', e.target.value)}
                    placeholder={t.allPolos}
                    options={clientPoloOptions(clientPolos)}
                />
            </FormField>
        </>
    );
}

export function JurimetriaFilterForm({
    state,
    members,
    clientPolos,
}: {
    state: JurimetriaForm;
    members: Members;
    clientPolos: string[];
}) {
    return (
        <Card className="p-4">
            <form onSubmit={state.submit} noValidate className="grid gap-4 sm:grid-cols-2 lg:grid-cols-5">
                <fieldset className="contents">
                    <legend className="sr-only">{t.filters}</legend>
                    <PeriodFields state={state} />
                    <ScopeFields state={state} members={members} clientPolos={clientPolos} />
                    <div className="flex items-end">
                        <Button type="submit">{t.apply}</Button>
                    </div>
                </fieldset>
            </form>
        </Card>
    );
}
