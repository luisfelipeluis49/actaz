import { type FormEvent, useState } from 'react';

import { DEFAULT_EXPIRY_DAYS, MAX_EXPIRY_DAYS, publicApiText } from '../../../i18n/publicApi';
import { Button, Card, CardContent, CardHeader, CardTitle, FormField, Input } from '../../ui';
import { ChoiceGroup } from './ChoiceGroup';
import type { FieldErrors, ScopeOption } from './types';
import { useSubmit } from './useSubmit';

const t = publicApiText.tokens;

export type TokenDraft = { name: string; scopes: string[]; expires: string };

const EMPTY: TokenDraft = { name: '', scopes: [], expires: String(DEFAULT_EXPIRY_DAYS) };

/** Client-side checks mirroring the server, so obvious mistakes never leave the browser. */
export function validateToken(draft: TokenDraft): FieldErrors {
    const errors: FieldErrors = {};
    const days = Number(draft.expires);
    if (draft.name.trim() === '') errors.name = t.nameRequired;
    if (draft.scopes.length === 0) errors.scopes = t.scopesRequired;
    if (!Number.isInteger(days) || days < 1 || days > MAX_EXPIRY_DAYS) errors.expires_in_days = t.expiresInvalid;
    return errors;
}

/** Exactly the fields of `CreateTokenInput` (deny_unknown_fields). */
export function tokenPayload(draft: TokenDraft) {
    return { name: draft.name.trim(), scopes: draft.scopes, expires_in_days: Number(draft.expires) };
}

export function TokenCreateForm({ scopes }: { scopes: ScopeOption[] }) {
    const [draft, setDraft] = useState<TokenDraft>(EMPTY);
    const { submit, processing, errors, setErrors } = useSubmit();
    const onSubmit = (event: FormEvent) => {
        event.preventDefault();
        const local = validateToken(draft);
        if (Object.keys(local).length > 0) return setErrors(local);
        submit('post', '/adm/api/tokens', tokenPayload(draft), () => setDraft(EMPTY));
    };
    return (
        <Card as="section" aria-labelledby="pat-create-title">
            <CardHeader>
                <CardTitle as="h3" id="pat-create-title">
                    {t.createTitle}
                </CardTitle>
            </CardHeader>
            <CardContent>
                <form onSubmit={onSubmit} noValidate className="space-y-4" data-form="token">
                    <TokenFields draft={draft} setDraft={setDraft} errors={errors} scopes={scopes} />
                    <Button
                        type="submit"
                        loading={processing}
                        loadingLabel={t.submitting}
                        disabled={scopes.length === 0}
                    >
                        {t.submit}
                    </Button>
                </form>
            </CardContent>
        </Card>
    );
}

type FieldsProps = {
    draft: TokenDraft;
    setDraft: (next: TokenDraft) => void;
    errors: FieldErrors;
    scopes: ScopeOption[];
};

function TokenFields({ draft, setDraft, errors, scopes }: FieldsProps) {
    return (
        <>
            <FormField label={t.name} hint={t.nameHint} error={errors.name} required>
                <Input
                    name="name"
                    value={draft.name}
                    maxLength={120}
                    autoComplete="off"
                    required
                    onChange={(e) => setDraft({ ...draft, name: e.target.value })}
                />
            </FormField>
            <ChoiceGroup
                name="scopes"
                legend={t.scopes}
                hint={t.scopesHint}
                emptyText={t.noScopes}
                choices={scopes}
                value={draft.scopes}
                error={errors.scopes}
                onChange={(next) => setDraft({ ...draft, scopes: next })}
            />
            <FormField label={t.expires} hint={t.expiresHint} error={errors.expires_in_days} required>
                <Input
                    name="expires_in_days"
                    type="number"
                    inputMode="numeric"
                    min={1}
                    max={MAX_EXPIRY_DAYS}
                    value={draft.expires}
                    className="max-w-32"
                    onChange={(e) => setDraft({ ...draft, expires: e.target.value })}
                />
            </FormField>
        </>
    );
}
