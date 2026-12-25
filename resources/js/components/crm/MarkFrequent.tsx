import { useHttp } from '@inertiajs/react';
import { type FormEvent, useId, useState } from 'react';

import { conflictText } from '../../i18n/crm';
import { frequentText as text } from '../../i18n/frequentParties';
import { Button, Dialog, FormField, Input, Notice, Select, Textarea } from '../ui';

type Choice = { name: string; reason: string; cnpj: string };

/** Message for a failed mark: the server's 409 message, forbidden or generic. */
function failure(status: number, data: string): string {
    if (status === 403) return conflictText.forbidden;
    if (status !== 409) return conflictText.failed;
    try {
        const message: unknown = JSON.parse(data)?.message;
        return typeof message === 'string' ? message : conflictText.resultChanged;
    } catch {
        return conflictText.resultChanged;
    }
}

function useMark<Response>(root: string, names: string[], onMarked: (response: Response) => void) {
    const only = names.length === 1 ? names[0] : '';
    const form = useHttp<Choice, Response>({ name: only, reason: '', cnpj: '' });
    const [open, setOpen] = useState(false);
    const [error, setError] = useState('');
    const begin = () => {
        form.clearErrors();
        form.setData({ name: only, reason: '', cnpj: '' });
        setError('');
        setOpen(true);
    };
    const close = () => {
        if (!form.processing) setOpen(false);
    };
    const submit = (event: FormEvent<HTMLFormElement>) => {
        event.preventDefault();
        if (form.processing) return;
        setError('');
        const options = {
            onSuccess: (response: Response) => {
                setOpen(false);
                onMarked(response);
            },
            onHttpException: ({ status, data }: { status: number; data: string }) => setError(failure(status, data)),
            onNetworkError: () => setError(conflictText.failed),
        };
        void form.post(`${root}/partes-frequentes`, options).catch(() => {});
    };
    return { form, open, error, begin, close, submit };
}

type Model = ReturnType<typeof useMark<unknown>>;

function PartyField({ mark, names, id }: { mark: Model; names: string[]; id: string }) {
    const { form } = mark;
    if (names.length === 1) {
        return (
            <p className="text-sm [overflow-wrap:anywhere]">
                <span className="text-foreground-muted">{text.party}: </span>
                <span className="font-medium">{names[0]}</span>
            </p>
        );
    }
    return (
        <FormField id={`${id}-name`} label={text.party} error={form.errors.name} required>
            <Select
                value={form.data.name}
                onChange={(event) => form.setData('name', event.target.value)}
                placeholder={text.chooseParty}
                options={names.map((name) => ({ value: name, label: name }))}
            />
        </FormField>
    );
}

function MarkForm({ mark, names, id }: { mark: Model; names: string[]; id: string }) {
    const { form, error, submit } = mark;
    return (
        <form id={id} className="space-y-4" onSubmit={submit}>
            <PartyField mark={mark} names={names} id={id} />
            <FormField
                id={`${id}-reason`}
                label={text.reason}
                hint={text.reasonHelp}
                error={form.errors.reason}
                required
            >
                <Textarea
                    value={form.data.reason}
                    onChange={(event) => form.setData('reason', event.target.value)}
                    maxLength={300}
                />
            </FormField>
            <FormField id={`${id}-cnpj`} label={text.cnpj} hint={text.cnpjHelp} error={form.errors.cnpj}>
                <Input
                    value={form.data.cnpj}
                    onChange={(event) => form.setData('cnpj', event.target.value)}
                    maxLength={24}
                    autoComplete="off"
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

type Props<Response> = {
    /** The address of the case or the opportunity that was checked. */
    root: string;
    /** The names of the row that may be marked, as the server offers them. */
    names: string[];
    onMarked: (response: Response) => void;
};

/** "Do not warn about this party again", with its effect and the reason. */
export function MarkFrequent<Response>({ root, names, onMarked }: Props<Response>) {
    const id = useId();
    const mark = useMark<Response>(root, names, onMarked);
    const footer = (
        <>
            <Button variant="secondary" onClick={mark.close}>
                {text.cancel}
            </Button>
            <Button type="submit" form={id} loading={mark.form.processing}>
                {text.save}
            </Button>
        </>
    );
    return (
        <>
            <Button size="sm" variant="secondary" onClick={mark.begin}>
                {text.mark}
            </Button>
            <Dialog
                open={mark.open}
                onClose={mark.close}
                busy={mark.form.processing}
                closeOnBackdrop={false}
                title={text.mark}
                description={text.effect}
                footer={footer}
            >
                <MarkForm mark={mark as unknown as Model} names={names} id={id} />
            </Dialog>
        </>
    );
}
