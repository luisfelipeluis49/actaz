import { type InertiaFormProps, router, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import { useSingleFlight } from '../../../../lib/useSingleFlight';
import { formatIsoDateBR } from '../../../../i18n/cases';
import { clientFundsText as text } from '../../../../i18n/client-funds';
import { Button, Card, FormField, Input, TableBody, TableCell, TableRow, Textarea } from '../../../ui';
import { FinanceTable, HeadRow, MutedText, rowHeaderClass, SectionTitle } from '../shared';
import { CaseSelect, ClientSelect, SelectField } from './FundsFields';
import { type Authorization, authorizationKindLabel, type ClientFundsProps, path } from './funds-types';

type AuthorizationData = {
    contact_id: string;
    legal_case_id: string;
    kind: string;
    document_reference: string;
    clause: string;
    signed_on: string;
};
type AuthorizationForm = InertiaFormProps<AuthorizationData>;

function useAuthorizationForm() {
    const authorizationForm = useForm<AuthorizationData>({
        contact_id: '',
        legal_case_id: '',
        kind: 'clausula_contratual',
        document_reference: '',
        clause: '',
        signed_on: '',
    });
    function submitAuthorization(event: FormEvent) {
        event.preventDefault();
        authorizationForm.transform((data) => ({
            ...data,
            legal_case_id: data.legal_case_id ? Number(data.legal_case_id) : null,
            clause: data.kind === 'clausula_contratual' ? data.clause : null,
            signed_on: data.kind === 'autorizacao_especial' ? data.signed_on : null,
        }));
        authorizationForm.post(`${path}/autorizacoes`);
    }
    return { authorizationForm, submitAuthorization };
}

/** Contract clause text, or the signature date of a special authorization. */
function ClauseOrDateField({ form }: { form: AuthorizationForm }) {
    if (form.data.kind === 'clausula_contratual') {
        return (
            <FormField label={text.clauseText} className="sm:col-span-2">
                <Textarea
                    maxLength={500}
                    rows={3}
                    required
                    value={form.data.clause}
                    onChange={(event) => form.setData('clause', event.target.value)}
                />
            </FormField>
        );
    }
    return (
        <FormField label={text.signedDate}>
            <Input
                type="date"
                required
                value={form.data.signed_on}
                onChange={(event) => form.setData('signed_on', event.target.value)}
            />
        </FormField>
    );
}

function AuthorizationFields({ props, form }: { props: ClientFundsProps; form: AuthorizationForm }) {
    return (
        <>
            <ClientSelect
                clients={props.clients}
                value={form.data.contact_id}
                onChange={(value) => form.setData('contact_id', value)}
            />
            <CaseSelect
                cases={props.cases}
                contactId={form.data.contact_id}
                value={form.data.legal_case_id}
                emptyLabel={text.allClientCases}
                onChange={(value) => form.setData('legal_case_id', value)}
            />
            <SelectField
                label={text.authorizationType}
                value={form.data.kind}
                onChange={(value) => form.setData('kind', value)}
            >
                <option value="clausula_contratual">{text.authorizationTypeLabels.clausula_contratual}</option>
                <option value="autorizacao_especial">{text.signedSpecialAuthorization}</option>
            </SelectField>
            <FormField label={text.documentReference}>
                <Input
                    maxLength={160}
                    required
                    value={form.data.document_reference}
                    onChange={(event) => form.setData('document_reference', event.target.value)}
                />
            </FormField>
            <ClauseOrDateField form={form} />
        </>
    );
}

function RevokeButton({ authorizationId }: { authorizationId: number }) {
    const { run, sending } = useSingleFlight();
    const revoke = () =>
        void run((done) => router.post(`${path}/autorizacoes/${authorizationId}/revogar`, {}, { onFinish: done }));
    return (
        <Button variant="secondary" size="sm" disabled={sending} onClick={revoke}>
            {text.revoke}
        </Button>
    );
}

function AuthorizationRow({ authorization }: { authorization: Authorization }) {
    return (
        <TableRow>
            <th scope="row" className={rowHeaderClass}>
                {authorization.client_name}
            </th>
            <TableCell>{authorizationKindLabel(authorization.kind)}</TableCell>
            <TableCell>{authorization.document_reference}</TableCell>
            <TableCell>{authorization.clause ?? formatIsoDateBR(authorization.signed_on)}</TableCell>
            <TableCell>{authorization.revoked ? text.revoked : text.valid}</TableCell>
            <TableCell>{!authorization.revoked && <RevokeButton authorizationId={authorization.id} />}</TableCell>
        </TableRow>
    );
}

function AuthorizationTable({ authorizations }: { authorizations: Authorization[] }) {
    const columns = [
        text.client,
        text.authorizationType,
        text.documentReference,
        `${text.clauseText} / ${text.signedDate}`,
        text.tableLabels.status,
        text.action,
    ];
    return (
        <FinanceTable label={text.tableLabels.authorizationList} minWidth="min-w-[760px]">
            <HeadRow labels={columns} />
            <TableBody>
                {authorizations.map((authorization) => (
                    <AuthorizationRow key={authorization.id} authorization={authorization} />
                ))}
            </TableBody>
        </FinanceTable>
    );
}

/** Fee-retention authorizations (contract clause or signed special authorization). */
export function AuthorizationSection({ props }: { props: ClientFundsProps }) {
    const { authorizationForm, submitAuthorization } = useAuthorizationForm();
    return (
        <Card as="section" aria-labelledby="authorization-heading" className="space-y-4 p-5">
            <SectionTitle id="authorization-heading" size="lg">
                {text.authorizations}
            </SectionTitle>
            <MutedText>{text.authorizationExplanation}</MutedText>
            <form onSubmit={submitAuthorization} className="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
                <AuthorizationFields props={props} form={authorizationForm} />
                <Button type="submit" className="self-end" disabled={authorizationForm.processing}>
                    {text.registerAuthorization}
                </Button>
            </form>
            <AuthorizationTable authorizations={props.authorizations} />
        </Card>
    );
}
