import { useId, useState } from 'react';

import { conflictText as text } from '../../i18n/crm';
import { Button, Dialog, FormField, Notice, Textarea } from '../ui';
import type { ClearanceModel } from './useClearance';

function ClearanceForm({ clearance, id, close }: { clearance: ClearanceModel; id: string; close: () => void }) {
    const { form, error, field, submit } = clearance;
    return (
        <form id={id} className="space-y-4" onSubmit={(event) => submit(event, close)}>
            <FormField
                id={`${id}-justification`}
                label={text.justification}
                hint={text.justificationHelp}
                error={form.errors.justification}
                required
            >
                <Textarea
                    ref={field}
                    value={form.data.justification}
                    onChange={(event) => form.setData('justification', event.target.value)}
                    minLength={20}
                    maxLength={2000}
                />
            </FormField>
            {error && (
                <Notice tone="danger" role="alert">
                    {error}
                </Notice>
            )}
        </form>
    );
}

type Props = {
    clearance: ClearanceModel;
    /** The report on the screen: the server refuses the clearance if it changed. */
    snapshot: string;
    disabled?: boolean;
};

/** Stays open while it saves: neither Escape nor a click outside loses the justification. */
export function ConflictClearance({ clearance, snapshot, disabled }: Props) {
    const [open, setOpen] = useState(false);
    const id = useId();
    const { form, start } = clearance;
    const close = () => {
        if (form.processing) return;
        setOpen(false);
        form.resetAndClearErrors();
    };
    const begin = () => {
        start(snapshot);
        setOpen(true);
    };
    const footer = (
        <>
            <Button variant="secondary" onClick={close}>
                {text.cancel}
            </Button>
            <Button type="submit" form={id} loading={form.processing}>
                {text.saveClearance}
            </Button>
        </>
    );
    return (
        <>
            <Button size="sm" variant="secondary" disabled={disabled} onClick={begin}>
                {text.release}
            </Button>
            <Dialog open={open} onClose={close} closeOnBackdrop={false} title={text.release} footer={footer}>
                <ClearanceForm clearance={clearance} id={id} close={() => setOpen(false)} />
            </Dialog>
        </>
    );
}
