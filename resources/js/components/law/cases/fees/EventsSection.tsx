import { Form } from '@inertiajs/react';

import { Button, Input, Select } from '@/components/ui';

import EventCard from './EventCard';
import { type Agreement, type FeeEvent, kinds, type Member } from './types';
import { bigControl, FeeLabel, FeeSection, FormErrors, formGridClass, FormTitle } from './ui';

interface FormProps {
    caseId: number;
    agreements: Agreement[];
    members: Member[];
}

function EventFields({ agreements }: { agreements: Agreement[] }) {
    return (
        <>
            <FeeLabel text="Natureza">
                <Select name="kind" required className={bigControl}>
                    <option value="contratual">Contratual</option>
                    <option value="exito">Êxito</option>
                    <option value="sucumbencia">Sucumbência</option>
                </Select>
            </FeeLabel>
            <FeeLabel text="Valor em reais">
                <Input className={bigControl} name="amount_brl" inputMode="decimal" required placeholder="0,00" />
            </FeeLabel>
            <FeeLabel text="Acordo relacionado">
                <Select name="agreement_id" className={bigControl}>
                    <option value="">Sem acordo vinculado</option>
                    {agreements.map((agreement) => (
                        <option key={agreement.id} value={agreement.id}>
                            Versão {agreement.version} — {kinds[agreement.fee_kind]}
                        </option>
                    ))}
                </Select>
            </FeeLabel>
            <FeeLabel text="Parte adversa (ID do contato)">
                <Input className={bigControl} name="opposing_contact_id" type="number" min="1" />
            </FeeLabel>
        </>
    );
}

function ResponsibleAndEvidence({ members }: { members: Member[] }) {
    return (
        <>
            <FeeLabel text="Advogado responsável">
                <Select name="responsible_membership_id" className={bigControl}>
                    <option value="">Sem responsável definido</option>
                    {members.map((member) => (
                        <option key={member.id} value={member.id}>
                            {member.name} — {member.vinculo}
                        </option>
                    ))}
                </Select>
            </FeeLabel>
            <FeeLabel text="Data da decisão ou acordo">
                <Input className={bigControl} name="recognition_on" type="date" required />
            </FeeLabel>
            <FeeLabel text="Referência da evidência (até 120 caracteres)" wide>
                <Input className={bigControl} name="evidence_reference" maxLength={120} />
            </FeeLabel>
        </>
    );
}

function NewEventForm({ caseId, agreements, members }: FormProps) {
    return (
        <Form
            action={`/erp/juridico/cases/${caseId}/honorarios/eventos`}
            method="post"
            className={`mt-6 ${formGridClass}`}
        >
            {({ errors, processing }) => (
                <>
                    <FormTitle>Registrar previsão condicional</FormTitle>
                    <EventFields agreements={agreements} />
                    <ResponsibleAndEvidence members={members} />
                    <FormErrors errors={errors} />
                    <Button type="submit" size="lg" disabled={processing}>
                        Registrar previsão
                    </Button>
                </>
            )}
        </Form>
    );
}

interface Props extends FormProps {
    events: FeeEvent[];
    canManage: boolean;
    canCancel: boolean;
}

/** Fee events from forecast to realised revenue (#43). */
export default function EventsSection({ caseId, events, agreements, members, canManage, canCancel }: Props) {
    return (
        <FeeSection id="events-title" title="Eventos de honorários">
            {events.length === 0 ? (
                <p className="mb-4 text-sm text-foreground-muted">Nenhum evento registrado.</p>
            ) : (
                <div className="space-y-4">
                    {events.map((item) => (
                        <EventCard
                            key={item.event.id}
                            caseId={caseId}
                            item={item}
                            canManage={canManage}
                            canCancel={canCancel}
                        />
                    ))}
                </div>
            )}
            {canManage && <NewEventForm caseId={caseId} agreements={agreements} members={members} />}
        </FeeSection>
    );
}
