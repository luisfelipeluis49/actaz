import { Form } from '@inertiajs/react';

import { Button, Input, Select } from '@/components/ui';

import type { Agreement, Destaque, FeeEvent } from './types';
import {
    bigControl,
    ConfirmCheckbox,
    FeeLabel,
    FeeSection,
    FormErrors,
    formGridClass,
    FormTitle,
    WarningNote,
} from './ui';

const destaqueUrl = (caseId: number) => `/erp/juridico/cases/${caseId}/honorarios/destaques`;

/** Draft → ready to file; warns about an ended mandate or an issuance already recorded. */
function ReadyForm({ caseId, request }: { caseId: number; request: Destaque }) {
    return (
        <Form
            action={`${destaqueUrl(caseId)}/${request.id}/pronto`}
            method="post"
            className="mt-3 flex flex-wrap items-center gap-3"
        >
            {({ errors, processing }) => (
                <>
                    {request.ended_mandate && (
                        <WarningNote>
                            O mandato tem data de encerramento registrada ou o processo está encerrado. Uma medida
                            autônoma pode ser necessária.
                        </WarningNote>
                    )}
                    {request.issuance_already_recorded && (
                        <WarningNote>
                            Já há emissão registrada para este evento; o pedido deveria ser preparado antes da
                            expedição.
                        </WarningNote>
                    )}
                    {request.ended_mandate && (
                        <ConfirmCheckbox name="confirm_ended_mandate">
                            Confirmo ciência do encerramento do mandato e da possível necessidade de medida autônoma
                        </ConfirmCheckbox>
                    )}
                    {Object.entries(errors).map(([key, value]) => (
                        <span key={key} role="alert" className="text-sm text-danger">
                            {value}
                        </span>
                    ))}
                    <Button type="submit" variant="secondary" size="lg" disabled={processing}>
                        Preparar para protocolo
                    </Button>
                </>
            )}
        </Form>
    );
}

function FilingWarnings({ request }: { request: Destaque }) {
    return (
        <>
            {request.ended_mandate && (
                <WarningNote>
                    O mandato tem data de encerramento registrada ou o processo está encerrado. Confirme antes de
                    registrar o protocolo.
                </WarningNote>
            )}
            {request.issuance_already_recorded && (
                <WarningNote>
                    A emissão foi registrada desde que o pedido ficou pronto. Confirme que revisou a possibilidade de
                    protocolo anterior à expedição.
                </WarningNote>
            )}
            {request.ended_mandate && (
                <ConfirmCheckbox name="confirm_ended_mandate">
                    Confirmo ciência do encerramento do mandato
                </ConfirmCheckbox>
            )}
            {request.issuance_already_recorded && (
                <ConfirmCheckbox name="confirm_issuance_already_recorded">
                    Confirmo que revisei a emissão já registrada
                </ConfirmCheckbox>
            )}
        </>
    );
}

/** Ready → filed: records the filing after the required confirmations. */
function FilingForm({ caseId, request }: { caseId: number; request: Destaque }) {
    return (
        <Form action={`${destaqueUrl(caseId)}/${request.id}/protocolo`} method="post" className="mt-3">
            {({ errors, processing }) => (
                <div className="grid gap-3">
                    <FilingWarnings request={request} />
                    <FormErrors errors={errors} wide={false} />
                    <Button
                        type="submit"
                        variant="secondary"
                        size="lg"
                        disabled={processing}
                        className="justify-self-start"
                    >
                        Registrar protocolo
                    </Button>
                </div>
            )}
        </Form>
    );
}

function DestaqueCard({ caseId, request, canManage }: { caseId: number; request: Destaque; canManage: boolean }) {
    return (
        <article className="mb-4 rounded-card border border-border bg-surface p-4">
            <h3 className="font-semibold text-foreground">
                Pedido {request.id} · {request.status.replaceAll('_', ' ')}
            </h3>
            <p className="mt-1 text-sm text-foreground-muted">
                Referência: {request.lifting_reference}
                {request.event_id ? ` · Evento ${request.event_id}` : ''}
            </p>
            {canManage && request.status === 'rascunho' && <ReadyForm caseId={caseId} request={request} />}
            {canManage && request.status === 'pronto_para_protocolo' && (
                <FilingForm caseId={caseId} request={request} />
            )}
        </article>
    );
}

function DraftFields({ agreements, events }: { agreements: Agreement[]; events: FeeEvent[] }) {
    return (
        <>
            <FeeLabel text="Acordo escrito">
                <Select name="agreement_id" required className={bigControl}>
                    <option value="">Selecione</option>
                    {agreements.map((agreement) => (
                        <option key={agreement.id} value={agreement.id}>
                            Versão {agreement.version}
                        </option>
                    ))}
                </Select>
            </FeeLabel>
            <FeeLabel text="Evento do levantamento">
                <Select name="event_id" required className={bigControl}>
                    <option value="">Selecione</option>
                    {events.map(({ event }) => (
                        <option key={event.id} value={event.id}>
                            Evento {event.id} · {event.event_kind}
                        </option>
                    ))}
                </Select>
            </FeeLabel>
            <FeeLabel text="Referência do levantamento / RPV / precatório" wide>
                <Input name="lifting_reference" maxLength={120} required className={bigControl} />
            </FeeLabel>
        </>
    );
}

function NewDraftForm({ caseId, agreements, events }: { caseId: number; agreements: Agreement[]; events: FeeEvent[] }) {
    return (
        <Form action={destaqueUrl(caseId)} method="post" className={formGridClass}>
            {({ errors, processing }) => (
                <>
                    <FormTitle>Novo pedido em rascunho</FormTitle>
                    <DraftFields agreements={agreements} events={events} />
                    <FormErrors errors={errors} />
                    <Button type="submit" size="lg" disabled={processing}>
                        Criar rascunho
                    </Button>
                </>
            )}
        </Form>
    );
}

interface Props {
    caseId: number;
    requests: Destaque[];
    agreements: Agreement[];
    events: FeeEvent[];
    canManage: boolean;
}

/** Requests to have the fees paid out separately ("destaque"), prepared before the lifting / RPV / precatório. */
export default function DestaqueSection({ caseId, requests, agreements, events, canManage }: Props) {
    return (
        <FeeSection
            id="destaque-title"
            title="Pedidos de destaque de honorários"
            intro="O pedido precisa ser preparado antes da expedição do levantamento, RPV ou precatório."
        >
            {requests.map((request) => (
                <DestaqueCard key={request.id} caseId={caseId} request={request} canManage={canManage} />
            ))}
            {canManage && <NewDraftForm caseId={caseId} agreements={agreements} events={events} />}
        </FeeSection>
    );
}
