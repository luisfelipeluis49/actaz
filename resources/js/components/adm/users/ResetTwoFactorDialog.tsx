import { useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { teamText } from '../../../i18n/team';
import { Button, Dialog, FormField, Input, Textarea } from '../../ui';
import { errorText } from '../AdmUi';
import type { MemberRow } from './model';

const text = teamText.twoFactor;
const FORM_ID = 'reset-two-factor-form';

type Reset = { reason: string; current_password: string; code: string; member?: string };

function useReset(member: MemberRow, onClose: () => void) {
    const form = useForm<Reset>({ reason: '', current_password: '', code: '' });
    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.post(`/adm/users/${member.id}/verificacao`, {
            preserveScroll: true,
            onSuccess: onClose,
            onError: () => form.setData((data) => ({ ...data, current_password: '', code: '' })),
        });
    };
    return { form, submit };
}

type ResetForm = ReturnType<typeof useReset>['form'];

/** The administrator's own password, and their code when they use one. */
function Proof({ form, askCode }: { form: ResetForm; askCode: boolean }) {
    const { data, errors, setData } = form;
    return (
        <>
            <FormField id="reset-2fa-password" label={text.password} error={errors.current_password}>
                <Input
                    type="password"
                    required
                    autoComplete="current-password"
                    value={data.current_password}
                    onChange={(e) => setData('current_password', e.target.value)}
                />
            </FormField>
            {askCode && (
                <FormField id="reset-2fa-code" label={text.code} hint={text.codeHint} error={errors.code}>
                    <Input
                        required
                        autoComplete="one-time-code"
                        maxLength={32}
                        value={data.code}
                        onChange={(e) => setData('code', e.target.value)}
                        className="tabular-nums"
                    />
                </FormField>
            )}
        </>
    );
}

function Reason({ form }: { form: ResetForm }) {
    const { data, errors, setData } = form;
    return (
        <FormField id="reset-2fa-reason" label={text.reason} error={errors.reason}>
            <Textarea
                rows={2}
                required
                maxLength={500}
                value={data.reason}
                onChange={(e) => setData('reason', e.target.value)}
            />
        </FormField>
    );
}

type Props = { member: MemberRow; askCode: boolean; onClose: () => void };

/** Switches off the second factor of a member who lost it. */
export function ResetTwoFactorDialog({ member, askCode, onClose }: Props) {
    const { form, submit } = useReset(member, onClose);
    const { errors, processing } = form;
    const footer = (
        <>
            <Button variant="secondary" onClick={onClose} disabled={processing}>
                {teamText.cancel}
            </Button>
            <Button type="submit" form={FORM_ID} variant="danger" loading={processing}>
                {text.confirm}
            </Button>
        </>
    );
    return (
        <Dialog
            open
            onClose={onClose}
            busy={processing}
            closeOnBackdrop={false}
            title={text.title(member.name)}
            description={text.description}
            footer={footer}
        >
            <form id={FORM_ID} onSubmit={submit} className="flex flex-col gap-4">
                <Reason form={form} />
                <Proof form={form} askCode={askCode} />
                {errors.member && (
                    <p role="alert" className={errorText}>
                        {errors.member}
                    </p>
                )}
            </form>
        </Dialog>
    );
}
