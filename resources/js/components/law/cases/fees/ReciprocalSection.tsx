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
} from '@/components/ui';

import { datePt, type FeeEvent, type Member, type Reciprocal } from './types';
import { bigControl, FeeLabel, FeeSection, FormErrors, formGridClass, FormTitle, Money } from './ui';

function ReciprocalTable({ items, events }: { items: Reciprocal[]; events: FeeEvent[] }) {
    const eventAmount = (eventId: number) =>
        events.find(({ event }) => event.id === eventId)?.event.amount_cents ?? '0';
    return (
        <Table caption="Itens independentes da sucumbência recíproca" captionHidden className="min-w-[680px]">
            <TableHead>
                <tr>
                    <TableHeaderCell>Evento</TableHeaderCell>
                    <TableHeaderCell>Recebível da parte adversa</TableHeaderCell>
                    <TableHeaderCell>Obrigação informativa do cliente</TableHeaderCell>
                    <TableHeaderCell>Data</TableHeaderCell>
                </tr>
            </TableHead>
            <TableBody>
                {items.map((item) => (
                    <TableRow key={item.id}>
                        <th scope="row" className="px-4 py-3 text-left font-medium">
                            {item.case_reference} · evento {item.event_id}
                        </th>
                        <TableCell>
                            <Money cents={eventAmount(item.event_id)} />
                        </TableCell>
                        <TableCell>
                            <Money cents={item.amount_cents} /> · {item.client_name}
                        </TableCell>
                        <TableCell className="tabular-nums">{datePt(item.recorded_on)}</TableCell>
                    </TableRow>
                ))}
            </TableBody>
        </Table>
    );
}

function AmountFields() {
    return (
        <>
            <FeeLabel text="Contato da parte adversa (ID)">
                <Input name="opposing_contact_id" type="number" min="1" required className={bigControl} />
            </FeeLabel>
            <FeeLabel text="Sucumbência devida à sociedade">
                <Input
                    name="amount_to_firm_brl"
                    inputMode="decimal"
                    required
                    className={bigControl}
                    placeholder="0,00"
                />
            </FeeLabel>
            <FeeLabel text="Obrigação informativa do cliente">
                <Input
                    name="amount_from_client_brl"
                    inputMode="decimal"
                    required
                    className={bigControl}
                    placeholder="0,00"
                />
            </FeeLabel>
            <FeeLabel text="Data do registro">
                <Input name="recorded_on" type="date" required className={bigControl} />
            </FeeLabel>
        </>
    );
}

function ReciprocalForm({ caseId, members }: { caseId: number; members: Member[] }) {
    return (
        <Form
            action={`/erp/juridico/cases/${caseId}/honorarios/sucumbencia-reciproca`}
            method="post"
            className={`mt-5 ${formGridClass}`}
        >
            {({ errors, processing }) => (
                <>
                    <FormTitle>Registrar os dois itens</FormTitle>
                    <AmountFields />
                    <FeeLabel text="Referência da evidência" wide>
                        <Input name="evidence_reference" maxLength={120} className={bigControl} />
                    </FeeLabel>
                    <FeeLabel text="Advogado responsável pela sucumbência" wide>
                        <Select name="responsible_membership_id" className={bigControl} defaultValue="">
                            <option value="">Responsável indicado no processo</option>
                            {members.map((member) => (
                                <option key={member.id} value={member.id}>
                                    {member.name} · {member.vinculo}
                                </option>
                            ))}
                        </Select>
                    </FeeLabel>
                    <FormErrors errors={errors} />
                    <Button type="submit" size="lg" disabled={processing}>
                        Registrar sem compensar
                    </Button>
                </>
            )}
        </Form>
    );
}

interface Props {
    caseId: number;
    reciprocal: Reciprocal[];
    events: FeeEvent[];
    members: Member[];
    canManage: boolean;
}

/** Reciprocal loser-pays: the firm's receivable and the client's obligation stay separate, never netted. */
export default function ReciprocalSection({ caseId, reciprocal, events, members, canManage }: Props) {
    return (
        <FeeSection
            id="reciprocal-title"
            title="Sucumbência recíproca"
            intro="Os valores da sociedade e do cliente ficam em registros separados. O sistema não compensa nem liquida um valor pelo outro."
        >
            {reciprocal.length > 0 && <ReciprocalTable items={reciprocal} events={events} />}
            {canManage && <ReciprocalForm caseId={caseId} members={members} />}
        </FeeSection>
    );
}
