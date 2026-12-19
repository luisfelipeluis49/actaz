import { Form } from '@inertiajs/react';

import {
    Button,
    Input,
    Select,
    Table,
    TableBody,
    TableCell,
    TableHead,
    TableHeaderCell,
    TableRow,
    Textarea,
} from '@/components/ui';

import { type Agreement, datePt, kinds } from './types';
import { bigControl, FeeLabel, FeeSection, FormErrors, formGridClass, FormTitle, Money } from './ui';

function agreementValue(agreement: Agreement) {
    if (agreement.amount_cents) return <Money cents={agreement.amount_cents} />;
    if (agreement.success_bps !== null) return `${(agreement.success_bps / 100).toLocaleString('pt-BR')}%`;
    return 'Configuração por hora';
}

function contractReference(agreement: Agreement) {
    if (!agreement.contract_reference) return 'Não informado';
    const date = agreement.contract_reference_date ? datePt(agreement.contract_reference_date) : 'sem data';
    return `${agreement.contract_reference} (${date})`;
}

function AgreementRow({ agreement }: { agreement: Agreement }) {
    return (
        <TableRow>
            <th scope="row" className="px-4 py-3 text-left font-medium">
                v{agreement.version}
            </th>
            <TableCell>{kinds[agreement.fee_kind] ?? agreement.fee_kind}</TableCell>
            <TableCell>{agreementValue(agreement)}</TableCell>
            <TableCell>{contractReference(agreement)}</TableCell>
            <TableCell className="tabular-nums">
                {agreement.contract_filed_on ? datePt(agreement.contract_filed_on) : 'Não informado'}
            </TableCell>
            <TableCell className="tabular-nums">{datePt(agreement.effective_on)}</TableCell>
        </TableRow>
    );
}

function AgreementsTable({ agreements }: { agreements: Agreement[] }) {
    return (
        <Table caption="Versões dos acordos de honorários" captionHidden className="min-w-[760px]">
            <TableHead>
                <tr>
                    <TableHeaderCell>Versão</TableHeaderCell>
                    <TableHeaderCell>Tipo</TableHeaderCell>
                    <TableHeaderCell>Valor / percentual</TableHeaderCell>
                    <TableHeaderCell>Referência assinada</TableHeaderCell>
                    <TableHeaderCell>Juntado aos autos</TableHeaderCell>
                    <TableHeaderCell>Vigência</TableHeaderCell>
                </tr>
            </TableHead>
            <TableBody>
                {agreements.map((agreement) => (
                    <AgreementRow key={agreement.id} agreement={agreement} />
                ))}
            </TableBody>
        </Table>
    );
}

function AmountFields() {
    return (
        <>
            <FeeLabel text="Tipo de honorário">
                <Select name="fee_kind" required className={bigControl}>
                    <option value="contratual_fixo">Contratual fixo</option>
                    <option value="contratual_mensal">Contratual mensal</option>
                    <option value="exito">Êxito</option>
                    <option value="hora">Por hora (#43)</option>
                </Select>
            </FeeLabel>
            <FeeLabel text="Valor em reais">
                <Input className={bigControl} name="amount_brl" inputMode="decimal" placeholder="0,00" />
            </FeeLabel>
            <FeeLabel text="Percentual de êxito (bps)">
                <Input className={bigControl} name="success_bps" type="number" min="1" max="10000" />
            </FeeLabel>
            <FeeLabel text="Mínimo do êxito em reais">
                <Input className={bigControl} name="minimum_brl" inputMode="decimal" placeholder="0,00" />
            </FeeLabel>
            <FeeLabel text="Configuração horária">
                <Input className={bigControl} name="hourly_config_id" type="number" min="1" />
            </FeeLabel>
        </>
    );
}

function ContractFields() {
    return (
        <>
            <FeeLabel text="Referência do contrato assinado">
                <Input className={bigControl} name="contract_reference" maxLength={120} />
            </FeeLabel>
            <FeeLabel text="Data da referência">
                <Input className={bigControl} name="contract_reference_date" type="date" />
            </FeeLabel>
            <FeeLabel text="Data de juntada aos autos">
                <Input className={bigControl} name="contract_filed_on" type="date" />
            </FeeLabel>
            <FeeLabel text="Cláusula de retenção (até 500 caracteres)" wide>
                <Textarea className="text-base!" name="retention_clause" maxLength={500} rows={3} />
            </FeeLabel>
            <FeeLabel text="Vigente desde">
                <Input className={bigControl} name="effective_on" type="date" required />
            </FeeLabel>
        </>
    );
}

function NewAgreementForm({ caseId }: { caseId: number }) {
    return (
        <Form
            action={`/erp/juridico/cases/${caseId}/honorarios/acordos`}
            method="post"
            className={`mt-6 ${formGridClass}`}
        >
            {({ errors, processing }) => (
                <>
                    <FormTitle>Nova versão do acordo</FormTitle>
                    <AmountFields />
                    <ContractFields />
                    <FormErrors errors={errors} />
                    <Button type="submit" size="lg" disabled={processing}>
                        Salvar nova versão
                    </Button>
                </>
            )}
        </Form>
    );
}

/** Fee agreements: every version stays in the history; a change is a new version (#43). */
export default function AgreementsSection({
    caseId,
    agreements,
    canManage,
}: {
    caseId: number;
    agreements: Agreement[];
    canManage: boolean;
}) {
    return (
        <FeeSection id="agreements-title" title="Acordos e histórico de versões">
            {agreements.length === 0 ? (
                <p className="mb-4 text-sm text-foreground-muted">Nenhum acordo cadastrado.</p>
            ) : (
                <AgreementsTable agreements={agreements} />
            )}
            {agreements.some((agreement) => agreement.has_retention_clause) && (
                <p className="mt-3 text-sm text-foreground">
                    Há cláusula de retenção registrada no acordo. A consulta pela integração de valores de clientes está
                    disponível para o fluxo #134.
                </p>
            )}
            {canManage && <NewAgreementForm caseId={caseId} />}
        </FeeSection>
    );
}
