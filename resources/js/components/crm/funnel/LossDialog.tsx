import { type FormEvent, useState } from 'react';

import { funnelText as text, lossReasons } from '../../../i18n/crm';
import { Button, Dialog, FormField, Select } from '../../ui';
import type { FunnelMove } from './useFunnelMove';

const FORM = 'funnel-loss-form';
const reasons = Object.entries(lossReasons).map(([value, label]) => ({ value, label }));

function LossForm({ move }: { move: FunnelMove }) {
    const [reason, setReason] = useState('');
    function submit(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        move.submitLoss(reason);
    }
    return (
        <form id={FORM} onSubmit={submit}>
            <FormField id="funnel-loss-reason" label={text.lossReason} error={move.error} required>
                <Select
                    name="loss_reason"
                    value={reason}
                    onChange={(event) => setReason(event.target.value)}
                    placeholder={text.selectReason}
                    options={reasons}
                />
            </FormField>
        </form>
    );
}

/** A loss asks why. Leaving without an answer leaves the opportunity where it was. */
export function LossDialog({ move }: { move: FunnelMove }) {
    const { loss, processing, cancelLoss } = move;
    return (
        <Dialog
            open={loss !== null}
            onClose={cancelLoss}
            size="sm"
            title={text.markLost}
            description={loss && `${loss.card.title} · ${loss.card.contact_name}`}
            footer={
                <>
                    <Button variant="secondary" onClick={cancelLoss}>
                        {text.cancel}
                    </Button>
                    <Button type="submit" form={FORM} loading={processing}>
                        {text.markLost}
                    </Button>
                </>
            }
        >
            <LossForm move={move} />
        </Dialog>
    );
}
