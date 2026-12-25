import { Form } from '@inertiajs/react';
import { codeWords } from '../../../i18n/codes';

import {
    Button,
    Card,
    CardTitle,
    EmptyState,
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

export type SplitMember = { id: number; name: string; vinculo: string };
export type Agreement = {
    id: number;
    member_id: number;
    member_name: string;
    vinculo: string;
    firm_bps: number;
    lawyer_bps: number;
    signed_reference: string;
    valid_from: string;
    valid_until: string | null;
};

const tall = 'h-12 text-base';
export const vinculoLabels: Record<string, string> = {
    socio: 'Sócio',
    associado: 'Associado',
    empregado: 'Empregado',
    autonomo: 'Autônomo',
};
const vinculoOptions = Object.entries(vinculoLabels).map(([value, label]) => ({ value, label }));

function MemberForm({ member }: { member: SplitMember }) {
    return (
        <Form
            action={`/erp/financeiro/honorarios-sucumbencia/membros/${member.id}`}
            method="patch"
            className="grid items-end gap-3 border-b border-border pb-3 sm:grid-cols-[1fr_14rem_auto]"
        >
            {({ processing }) => (
                <>
                    <p className="font-medium text-foreground">
                        {member.name}
                        <span className="ml-2 text-sm font-normal text-foreground-muted">
                            {codeWords(vinculoLabels, member.vinculo)}
                        </span>
                    </p>
                    <FormField label="Atualizar vínculo">
                        <Select
                            name="vinculo"
                            defaultValue={member.vinculo}
                            className={tall}
                            options={vinculoOptions}
                        />
                    </FormField>
                    <Button type="submit" variant="secondary" size="lg" disabled={processing}>
                        Salvar
                    </Button>
                </>
            )}
        </Form>
    );
}

export function MembersSection({ members }: { members: SplitMember[] }) {
    return (
        <Card as="section" aria-labelledby="membership-vinculos" className="mb-8 p-5">
            <CardTitle as="h2" id="membership-vinculos" className="mb-4">
                Vínculo dos membros
            </CardTitle>
            <div className="space-y-3">
                {members.map((member) => (
                    <MemberForm key={member.id} member={member} />
                ))}
            </div>
        </Card>
    );
}

const percent = (bps: number) => `${(bps / 100).toLocaleString('pt-BR')}%`;

export function AgreementsTable({ agreements }: { agreements: Agreement[] }) {
    if (agreements.length === 0) return <EmptyState title="Nenhum acordo de rateio registrado" />;
    return (
        <Table caption="Acordos de rateio registrados" captionHidden className="min-w-[720px]">
            <TableHead>
                <tr>
                    <TableHeaderCell>Membro</TableHeaderCell>
                    <TableHeaderCell>Vínculo</TableHeaderCell>
                    <TableHeaderCell>Escritório</TableHeaderCell>
                    <TableHeaderCell>Advogado</TableHeaderCell>
                    <TableHeaderCell>Referência assinada</TableHeaderCell>
                    <TableHeaderCell>Vigência</TableHeaderCell>
                </tr>
            </TableHead>
            <TableBody>
                {agreements.map((agreement) => (
                    <TableRow key={agreement.id}>
                        <th scope="row" className="px-4 py-3 text-left align-top font-medium">
                            {agreement.member_name}
                        </th>
                        <TableCell>{vinculoLabels[agreement.vinculo]}</TableCell>
                        <TableCell className="tabular-nums">{percent(agreement.firm_bps)}</TableCell>
                        <TableCell className="tabular-nums">{percent(agreement.lawyer_bps)}</TableCell>
                        <TableCell>{agreement.signed_reference}</TableCell>
                        <TableCell className="tabular-nums">
                            {agreement.valid_from} – {agreement.valid_until ?? 'sem término'}
                        </TableCell>
                    </TableRow>
                ))}
            </TableBody>
        </Table>
    );
}

function AgreementFields({ members }: { members: SplitMember[] }) {
    return (
        <>
            <FormField label="Advogado">
                <Select name="member_id" required className={tall} placeholder="Selecione">
                    {members
                        .filter((member) => ['empregado', 'associado'].includes(member.vinculo))
                        .map((member) => (
                            <option key={member.id} value={member.id}>
                                {member.name} — {codeWords(vinculoLabels, member.vinculo)}
                            </option>
                        ))}
                </Select>
            </FormField>
            <FormField label="Percentual do escritório (bps)">
                <Input name="firm_bps" type="number" min="0" max="10000" required className={tall} />
            </FormField>
            <FormField label="Percentual do advogado (bps)">
                <Input name="lawyer_bps" type="number" min="0" max="10000" required className={tall} />
            </FormField>
            <FormField label="Referência assinada">
                <Input name="signed_reference" maxLength={120} required className={tall} />
            </FormField>
            <FormField label="Válido desde">
                <Input name="valid_from" type="date" required className={tall} />
            </FormField>
            <FormField label="Válido até">
                <Input name="valid_until" type="date" className={tall} />
            </FormField>
        </>
    );
}

export function AgreementForm({ members }: { members: SplitMember[] }) {
    return (
        <Form
            action="/erp/financeiro/honorarios-sucumbencia/rateios"
            method="post"
            className="mt-6 grid gap-4 border-t border-border pt-5 sm:grid-cols-2"
        >
            {({ errors, processing }) => (
                <>
                    <h3 className="text-base font-semibold text-foreground sm:col-span-2">
                        Registrar acordo de rateio
                    </h3>
                    <AgreementFields members={members} />
                    {Object.entries(errors).map(([key, value]) => (
                        <p key={key} role="alert" className="text-sm text-danger sm:col-span-2">
                            {value}
                        </p>
                    ))}
                    <Button type="submit" size="lg" disabled={processing}>
                        Registrar acordo
                    </Button>
                </>
            )}
        </Form>
    );
}
