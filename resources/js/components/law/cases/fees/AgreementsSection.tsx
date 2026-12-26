import { useState } from 'react';

import { AgreedFeeInfo } from '@/components/finance/AgreedFeeInfo';
import {
    FormField,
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

import { agreedFeesText as text } from '../../../../i18n/agreed-fees';
import { type BillingPlan, chargedOfFixed } from './billing-plan';
import { isFixed, PreviousFeeField } from './PreviousFee';
import { type Agreement, datePt, kinds, type StandingFee } from './types';
import { bigControl, FeeLabel, FeeSection, Money, NewRecordForm } from './ui';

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

function previousFeeText({ adds_to_previous: adds, replaced_versions: replaced }: Agreement) {
    if (adds === null) return null;
    if (replaced) return text.replacesVersions(replaced);
    return adds ? text.adds : text.replaces;
}

function AgreementRow({ agreement }: { agreement: Agreement }) {
    const previous = previousFeeText(agreement);
    return (
        <TableRow>
            <th scope="row" className="px-4 py-3 text-left font-medium">
                v{agreement.version}
            </th>
            <TableCell>{kinds[agreement.fee_kind] ?? agreement.fee_kind}</TableCell>
            <TableCell>
                {agreementValue(agreement)}
                {previous && <span className="block text-foreground-muted">{previous}</span>}
            </TableCell>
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

/**
 * Whether a new fee of this kind may replace one agreed before, so that a person must say it. A success fee always
 * comes on top, and a new price for hours takes the place of the old one.
 */
const asksPrevious = (kind: string, earlier: string[]) =>
    kind !== 'exito' && earlier.some((before) => before !== 'exito' && !(before === 'hora' && kind === 'hora'));

/** What the new version is asked about. */
type Before = { charged: string | null; standing: StandingFee[] };

/** `earlier`: the kinds of the fees agreed before; `charged`: the cents charged of the fixed fee in force. */
function AmountFields({ earlier, ...before }: Before & { earlier: string[] }) {
    const [kind, setKind] = useState('contratual_fixo');
    return (
        <>
            <FeeLabel text="Tipo de honorário">
                <Select
                    name="fee_kind"
                    required
                    className={bigControl}
                    value={kind}
                    onChange={(event) => setKind(event.target.value)}
                >
                    <option value="contratual_fixo">Contratual fixo</option>
                    <option value="contratual_mensal">Contratual mensal</option>
                    <option value="exito">Êxito</option>
                    <option value="hora">Por hora (#43)</option>
                </Select>
            </FeeLabel>
            <FormField label="Valor em reais" aside={<AgreedFeeInfo />}>
                <Input className={bigControl} name="amount_brl" inputMode="decimal" placeholder="0,00" />
            </FormField>
            {asksPrevious(kind, earlier) && (
                <PreviousFeeField wide bothFixed={isFixed(kind) && earlier.some(isFixed)} {...before} />
            )}
            <FormField label="Percentual de êxito (bps)" aside={<AgreedFeeInfo general />}>
                <Input className={bigControl} name="success_bps" type="number" min="1" max="10000" />
            </FormField>
            <FormField label="Mínimo do êxito em reais" aside={<AgreedFeeInfo />}>
                <Input className={bigControl} name="minimum_brl" inputMode="decimal" placeholder="0,00" />
            </FormField>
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

type FormProps = Before & { caseId: number; agreements: Agreement[] };

function NewAgreementForm({ caseId, agreements, ...before }: FormProps) {
    return (
        <NewRecordForm
            title="Nova versão do acordo"
            action={`/erp/juridico/cases/${caseId}/honorarios/acordos`}
            submit="Salvar nova versão"
        >
            <AmountFields earlier={agreements.map(({ fee_kind: kind }) => kind)} {...before} />
            <ContractFields />
        </NewRecordForm>
    );
}

/** Fee agreements: every version stays in the history; a change is a new version (#43). */
export default function AgreementsSection({
    caseId,
    agreements,
    standing,
    canManage,
    plan,
}: Omit<FormProps, 'charged'> & { canManage: boolean; plan: BillingPlan | null }) {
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
            {canManage && (
                <NewAgreementForm
                    caseId={caseId}
                    agreements={agreements}
                    charged={chargedOfFixed(plan)}
                    standing={standing}
                />
            )}
        </FeeSection>
    );
}
