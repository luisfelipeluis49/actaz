import { useState } from 'react';

import { AgreedFeeInfo } from '@/components/finance/AgreedFeeInfo';
import { FormField, Input, Select } from '@/components/ui';

import type { FeeSource } from './billing-plan';
import EventCard from './EventCard';
import { EventTargetField } from './EventTarget';
import { type Agreement, type FeeEvent, kinds, type Member } from './types';
import { bigControl, FeeLabel, FeeSection, NewRecordForm } from './ui';
import { codeWords } from '../../../../i18n/codes';
import { vinculoLabels } from '../../../finance/part-b/SplitAgreements';

interface FormProps {
    caseId: number;
    agreements: Agreement[];
    members: Member[];
    /** What a contractual event can stand for; `null` when the case has no monthly or fixed fee. */
    sources: FeeSource[] | null;
}

/** The court sets what the other party owes (sucumbência); every other amount is a price agreed with the client. */
function EventFields({ agreements, sources }: Pick<FormProps, 'agreements' | 'sources'>) {
    const [kind, setKind] = useState('contratual');
    return (
        <>
            <FeeLabel text="Natureza">
                <Select
                    name="kind"
                    required
                    className={bigControl}
                    value={kind}
                    onChange={(event) => setKind(event.target.value)}
                >
                    <option value="contratual">Contratual</option>
                    <option value="exito">Êxito</option>
                    <option value="sucumbencia">Sucumbência</option>
                </Select>
            </FeeLabel>
            <FormField label="Valor em reais" aside={kind !== 'sucumbencia' && <AgreedFeeInfo general />}>
                <Input className={bigControl} name="amount_brl" inputMode="decimal" required placeholder="0,00" />
            </FormField>
            {kind === 'contratual' && sources && <EventTargetField sources={sources} />}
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
                            {member.name} — {codeWords(vinculoLabels, member.vinculo)}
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

function NewEventForm({ caseId, agreements, members, sources }: FormProps) {
    return (
        <NewRecordForm
            title="Registrar previsão condicional"
            action={`/erp/juridico/cases/${caseId}/honorarios/eventos`}
            submit="Registrar previsão"
        >
            <EventFields agreements={agreements} sources={sources} />
            <ResponsibleAndEvidence members={members} />
        </NewRecordForm>
    );
}

interface Props extends FormProps {
    events: FeeEvent[];
    canManage: boolean;
    canCancel: boolean;
}

/** Fee events from forecast to realised revenue (#43). */
export default function EventsSection({ events, canManage, canCancel, ...form }: Props) {
    return (
        <FeeSection id="events-title" title="Eventos de honorários">
            {events.length === 0 ? (
                <p className="mb-4 text-sm text-foreground-muted">Nenhum evento registrado.</p>
            ) : (
                <div className="space-y-4">
                    {events.map((item) => (
                        <EventCard
                            key={item.event.id}
                            caseId={form.caseId}
                            item={item}
                            sources={form.sources}
                            canManage={canManage}
                            canCancel={canCancel}
                        />
                    ))}
                </div>
            )}
            {canManage && <NewEventForm {...form} />}
        </FeeSection>
    );
}
