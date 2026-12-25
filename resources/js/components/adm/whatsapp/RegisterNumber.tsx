import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { whatsappText } from '../../../i18n/whatsapp';
import { Button, FormField, Input, Notice } from '../../ui';
import { useGuardedVisit } from '../useGuardedVisit';
import { type ConnectionProp, showStatus } from './ConnectionStatus';

const text = whatsappText.register;

function useRegistration(firmId: number, connection: ConnectionProp) {
    const form = useForm({ pin: '' });
    const { submitting, run } = useGuardedVisit();
    const register = (event: FormEvent) => {
        event.preventDefault();
        // The revision on the screen: the PIN must not go to a number that another tab has saved since.
        form.transform((data) => ({ ...data, expected_revision: connection.revision }));
        run(
            (done) =>
                form.post(`/adm/whatsapp/${firmId}/register`, {
                    preserveScroll: true,
                    ...done,
                    onSuccess: () => {
                        form.setData('pin', '');
                        showStatus();
                    },
                }),
            {
                title: text.confirmTitle,
                description: text.confirmDescription(connection.meta_display_phone ?? connection.phone_number_id),
                confirmLabel: text.submit,
                tone: 'danger',
            },
        );
    };
    return { form, submitting, register };
}

/** Only for a number that Meta shows as not registered. The digits stay visible: nobody can read them later. */
export function RegisterNumber({ firmId, connection }: { firmId: number; connection: ConnectionProp }) {
    const { form, submitting, register } = useRegistration(firmId, connection);
    return (
        <form
            onSubmit={register}
            aria-labelledby="whatsapp-register-title"
            className="mt-5 space-y-4 border-y border-border py-5"
        >
            <div>
                <h3 id="whatsapp-register-title" className="text-sm font-semibold text-foreground">
                    {text.title}
                </h3>
                <p className="mt-1 text-sm text-foreground-muted">{text.intro}</p>
            </div>
            <Notice tone="warning">{text.warning}</Notice>
            <FormField id="pin" label={text.pin} hint={text.pinHint} error={form.errors.pin} required>
                <Input
                    value={form.data.pin}
                    onChange={(event) => form.setData('pin', event.target.value.replace(/\D/g, ''))}
                    inputMode="numeric"
                    autoComplete="off"
                    pattern="[0-9]{6}"
                    maxLength={6}
                    required
                    className="max-w-40 tabular-nums"
                />
            </FormField>
            <Button type="submit" loading={submitting} loadingLabel={text.submitting}>
                {text.submit}
            </Button>
        </form>
    );
}
