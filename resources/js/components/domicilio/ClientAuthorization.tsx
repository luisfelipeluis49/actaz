import { Form, router } from '@inertiajs/react';

import { formatIsoDateBR } from '../../i18n/cases';
import { unreadableText } from '../../i18n/unreadable';
import { SectionCard } from '../deadlines/surface';
import { Lively } from '../motion';
import { Button, FormField, Input, Select, useConfirm } from '../ui';

/** A client company's authorization checklist (J1) and its Domicílio representatives (#82). */

export interface ChecklistItem {
    on: string | null;
    reference: string | null;
    signed_by: string | null;
    recorded_by: string | null;
}

export interface Checklist {
    representation: ChecklistItem;
    authorization: ChecklistItem;
    dpa: ChecklistItem;
    complete: boolean;
}

export interface Representative {
    id: number;
    user_id: number;
    name: string;
    cpf: string;
    cpf_unreadable: boolean;
    active: boolean;
}

const ITEMS: {
    key: 'representation' | 'authorization' | 'dpa';
    title: string;
    help: string;
}[] = [
    {
        key: 'representation',
        title: '1. Credenciais e representantes no Domicílio',
        help: 'A empresa gerou as credenciais da API e cadastrou os CPFs dos advogados como representantes.',
    },
    {
        key: 'authorization',
        title: '2. Termo de autorização ou procuração com poderes expressos',
        help: 'Poderes específicos para receber citação e tomar ciência de intimações (art. 105 do CPC).',
    },
    {
        key: 'dpa',
        title: '3. Cláusula de tratamento de dados (DPA)',
        help: 'Autoriza o ActaZ a tratar os dados das comunicações como operador (LGPD).',
    },
];

function ChecklistFields({
    prefix,
    item,
    value,
    errors,
}: {
    prefix: string;
    item: (typeof ITEMS)[number];
    value: ChecklistItem;
    errors: Record<string, string>;
}) {
    return (
        <>
            <input type="hidden" name="item" value={item.key} />
            <FormField id={`${prefix}-on`} label="Data" error={errors.on}>
                <Input name="on" type="date" defaultValue={value.on ?? ''} />
            </FormField>
            <FormField id={`${prefix}-reference`} label="Referência do documento" error={errors.reference}>
                <Input name="reference" defaultValue={value.reference ?? ''} autoComplete="off" />
            </FormField>
            {item.key === 'authorization' && (
                <FormField id={`${prefix}-signed_by`} label="Assinado por" error={errors.signed_by}>
                    <Input name="signed_by" defaultValue={value.signed_by ?? ''} autoComplete="off" />
                </FormField>
            )}
        </>
    );
}

function ChecklistForm({
    clientId,
    item,
    value,
}: {
    clientId: number;
    item: (typeof ITEMS)[number];
    value: ChecklistItem;
}) {
    return (
        <Form
            action={`/erp/juridico/domicilio/${clientId}/checklist`}
            method="put"
            options={{ preserveScroll: true }}
            className="grid gap-3 md:grid-cols-3"
            noValidate
        >
            {({ errors, processing }) => (
                <>
                    <ChecklistFields prefix={`checklist-${item.key}`} item={item} value={value} errors={errors} />
                    <div className="flex items-end md:col-span-3">
                        <Button type="submit" variant="secondary" disabled={processing}>
                            Salvar item
                        </Button>
                    </div>
                </>
            )}
        </Form>
    );
}

function recordedText(value: ChecklistItem) {
    if (!value.on) {
        return 'Pendente.';
    }
    return `Registrado: ${formatIsoDateBR(value.on)} · ${value.reference ?? ''}${
        value.signed_by ? ` · assinado por ${value.signed_by}` : ''
    }${value.recorded_by ? ` · por ${value.recorded_by}` : ''}`;
}

export function ChecklistSection({
    clientId,
    checklist,
    canManage,
}: {
    clientId: number;
    checklist: Checklist;
    canManage: boolean;
}) {
    const description = checklist.complete
        ? 'Os três itens estão registrados.'
        : 'Os três itens são obrigatórios para ligar o monitoramento e abrir comunicações.';
    return (
        <SectionCard id="checklist" title="Autorização da empresa" description={description} className="mb-6">
            <ol className="space-y-5">
                {ITEMS.map((item) => (
                    <li key={item.key}>
                        <h3 className="text-sm font-medium text-foreground">{item.title}</h3>
                        <p className="mb-2 text-xs text-foreground-muted">{item.help}</p>
                        <p className="mb-2 text-xs text-foreground">{recordedText(checklist[item.key])}</p>
                        {canManage && <ChecklistForm clientId={clientId} item={item} value={checklist[item.key]} />}
                    </li>
                ))}
            </ol>
        </SectionCard>
    );
}

function RemoveRepresentative({ base, representative }: { base: string; representative: Representative }) {
    const confirm = useConfirm();
    const remove = async () => {
        const title = `Remover ${representative.name} dos representantes?`;
        if (!(await confirm({ title, confirmLabel: 'Remover representante', tone: 'danger' }))) return;
        router.delete(`${base}/representantes/${representative.id}`, { preserveScroll: true });
    };
    return (
        <Button size="sm" variant="secondary" onClick={remove}>
            Remover
        </Button>
    );
}

function RepresentativeList({
    base,
    representatives,
    canManage,
}: {
    base: string;
    representatives: Representative[];
    canManage: boolean;
}) {
    if (representatives.length === 0) {
        return <p className="mb-4 text-sm text-foreground-muted">Nenhum representante.</p>;
    }
    return (
        <Lively as="ul" className="mb-4 divide-y divide-border text-sm text-foreground">
            {representatives.map((r) => (
                <li key={r.id} className="flex items-center justify-between gap-2 py-2">
                    <span>
                        {r.name} · CPF {r.cpf}
                        {!r.active && ' · inativo'}
                        {r.cpf_unreadable && ` · ${unreadableText.domicilioCpf}`}
                    </span>
                    {canManage && <RemoveRepresentative base={base} representative={r} />}
                </li>
            ))}
        </Lively>
    );
}

function RepresentativeForm({ base, members }: { base: string; members: { id: number; name: string }[] }) {
    return (
        <Form
            action={`${base}/representantes`}
            method="post"
            options={{ preserveScroll: true }}
            resetOnSuccess
            className="grid gap-3 md:grid-cols-3"
            noValidate
        >
            {({ errors, processing }) => (
                <>
                    <FormField id="rep-user_id" label="Membro da equipe" error={errors.user_id}>
                        <Select name="user_id" defaultValue="" placeholder="Selecione">
                            {members.map((m) => (
                                <option key={m.id} value={m.id}>
                                    {m.name}
                                </option>
                            ))}
                        </Select>
                    </FormField>
                    <FormField
                        id="rep-cpf"
                        label="CPF"
                        error={errors.cpf}
                        hint="O mesmo CPF cadastrado pela empresa no Domicílio."
                    >
                        <Input name="cpf" inputMode="numeric" autoComplete="off" />
                    </FormField>
                    <div className="flex items-end">
                        <Button type="submit" variant="secondary" disabled={processing}>
                            Adicionar representante
                        </Button>
                    </div>
                </>
            )}
        </Form>
    );
}

export function RepresentativesSection({
    base,
    representatives,
    members,
    canManage,
}: {
    base: string;
    representatives: Representative[];
    members: { id: number; name: string }[];
    canManage: boolean;
}) {
    return (
        <SectionCard id="representatives" title="Representantes cadastrados no Domicílio" className="mb-6">
            <RepresentativeList base={base} representatives={representatives} canManage={canManage} />
            {canManage && <RepresentativeForm base={base} members={members} />}
        </SectionCard>
    );
}
