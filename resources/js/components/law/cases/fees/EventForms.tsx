import { Form } from '@inertiajs/react';

import { Button, Input } from '@/components/ui';

import FormFromButton from '../FormFromButton';
import { stages } from './types';
import { bigControl, FeeLabel, FormErrors } from './ui';

const transitionsUrl = (caseId: number, eventId: number) =>
    `/erp/juridico/cases/${caseId}/honorarios/eventos/${eventId}/transicoes`;

/** Moves a conditional forecast to "A receber" (issuance / settlement date and evidence). */
export function TransitionForm({ caseId, eventId, stage }: { caseId: number; eventId: number; stage: 'a_receber' }) {
    return (
        <Form
            action={transitionsUrl(caseId, eventId)}
            method="post"
            className="mt-4 grid gap-3 rounded-control bg-surface-subtle p-3 sm:grid-cols-2"
        >
            {({ errors, processing }) => (
                <>
                    <input type="hidden" name="stage" value={stage} />
                    <FeeLabel text="Data da expedição / liquidação">
                        <Input name="transitioned_on" type="date" required className={bigControl} />
                    </FeeLabel>
                    <FeeLabel text="Referência da evidência">
                        <Input name="evidence_reference" maxLength={120} className={bigControl} />
                    </FeeLabel>
                    <FormErrors errors={errors} />
                    <Button type="submit" variant="secondary" size="lg" disabled={processing}>
                        Avançar para {stages[stage]}
                    </Button>
                </>
            )}
        </Form>
    );
}

function CancelFields({ caseId, eventId, close }: { caseId: number; eventId: number; close: () => void }) {
    return (
        <Form
            action={transitionsUrl(caseId, eventId)}
            method="post"
            onSuccess={close}
            className="grid gap-3 sm:grid-cols-2"
        >
            {({ errors, processing }) => (
                <>
                    <input type="hidden" name="stage" value="cancelado" />
                    <FeeLabel text="Motivo administrativo do cancelamento" wide>
                        <Input name="cancel_reason" maxLength={160} required className={bigControl} />
                    </FeeLabel>
                    <FeeLabel text="Data do cancelamento">
                        <Input name="transitioned_on" type="date" required className={bigControl} />
                    </FeeLabel>
                    <input type="hidden" name="evidence_reference" value="" />
                    <FormErrors errors={errors} />
                    <div className="flex flex-wrap justify-end gap-2 sm:col-span-2">
                        <Button variant="ghost" size="sm" onClick={close}>
                            Voltar
                        </Button>
                        <Button type="submit" variant="danger" size="sm" disabled={processing}>
                            Cancelar evento
                        </Button>
                    </div>
                </>
            )}
        </Form>
    );
}

/** Administrative cancellation of a fee event, with a required reason. */
export function CancelEventForm({ caseId, eventId }: { caseId: number; eventId: number }) {
    return (
        <FormFromButton
            button="Cancelar evento"
            className="mt-3"
            form={(close) => <CancelFields caseId={caseId} eventId={eventId} close={close} />}
        />
    );
}

/** Reclassifies a settled "pending split" loser-pays amount once the split agreement exists. */
export function ReclassifyForm({ caseId, eventId }: { caseId: number; eventId: number }) {
    return (
        <Form
            action={`/erp/juridico/cases/${caseId}/honorarios/eventos/${eventId}/reclassificacao`}
            method="post"
            className="mt-4 rounded-control border border-border bg-warning-subtle p-3"
        >
            {({ errors, processing }) => (
                <>
                    <p className="mb-2 text-sm text-warning-emphasis">
                        Há um valor quitado pendente de rateio. Tente a reclassificação após registrar o acordo.
                    </p>
                    {Object.entries(errors).map(([key, value]) => (
                        <p key={key} role="alert" className="mb-2 text-sm text-danger">
                            {value}
                        </p>
                    ))}
                    <Button type="submit" variant="secondary" disabled={processing} className="h-11">
                        Reclassificar sucumbência
                    </Button>
                </>
            )}
        </Form>
    );
}
