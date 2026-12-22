import { router } from '@inertiajs/react';
import { useState } from 'react';

import { CREDENTIALS_BASE, credentialStatusTone, credentialsText, formatDay } from '../../../i18n/filingCredentials';
import { formatDateTime } from '../../../i18n/filingPackages';
import {
    Badge,
    Button,
    Dialog,
    Table,
    TableBody,
    TableCell,
    TableEmpty,
    TableHead,
    TableHeaderCell,
    TableRow,
} from '../../ui';
import { useSubmitOnce } from '../useSubmitOnce';
import { SectionCard } from '../../deadlines/surface';
import type { CredentialView } from './types';

const t = credentialsText.table;
const COLUMNS = [t.label, t.kind, t.owner, t.subject, t.expires, t.status, t.consented, t.actions];

/** "Revogar e expurgar": confirmation dialog warning that the key material is hard-deleted. */
function RevokeButton({ credential }: { credential: CredentialView }) {
    const [open, setOpen] = useState(false);
    const { submitting, start, finish } = useSubmitOnce();
    const revoke = () => {
        if (!start()) return;
        const onFinish = () => {
            finish();
            setOpen(false);
        };
        router.post(`${CREDENTIALS_BASE}/${credential.id}/revogar`, {}, { preserveScroll: true, onFinish });
    };
    const footer = (
        <>
            <Button type="button" variant="secondary" onClick={() => setOpen(false)}>
                {t.keep}
            </Button>
            <Button type="button" variant="danger" onClick={revoke} disabled={submitting} data-cred="revoke-confirm">
                {t.confirmRevoke}
            </Button>
        </>
    );
    return (
        <>
            <Button
                type="button"
                variant="danger"
                size="sm"
                onClick={() => setOpen(true)}
                aria-describedby={`cred-label-${credential.id}`}
            >
                {t.revoke}
            </Button>
            <Dialog open={open} onClose={() => setOpen(false)} title={t.revokeTitle} footer={footer} size="sm">
                <p className="mb-3 text-sm font-medium text-foreground">{credential.label}</p>
                <p className="text-sm text-foreground">{t.revokeWarning}</p>
            </Dialog>
        </>
    );
}

function SubjectCell({ credential }: { credential: CredentialView }) {
    return (
        <TableCell>
            <span className="block">{credential.subject_cn}</span>
            {credential.oab_masked && (
                <span className="block font-mono text-xs text-foreground-muted">{credential.oab_masked}</span>
            )}
        </TableCell>
    );
}

function CredentialRow({ credential }: { credential: CredentialView }) {
    return (
        <TableRow data-credential-id={credential.id}>
            <TableCell>
                <span id={`cred-label-${credential.id}`} className="font-medium text-foreground">
                    {credential.label}
                </span>
            </TableCell>
            <TableCell>
                <span className="block">{credential.kind_label}</span>
                <span className="block text-xs text-foreground-muted">{credential.provider_label}</span>
            </TableCell>
            <TableCell>{credential.owner_name ?? credentialsText.unknown}</TableCell>
            <SubjectCell credential={credential} />
            <TableCell className="tabular-nums">{formatDay(credential.expires_at)}</TableCell>
            <TableCell>
                <Badge tone={credentialStatusTone(credential.status)} data-cred-status={credential.status}>
                    {credential.status_label}
                </Badge>
            </TableCell>
            <TableCell className="tabular-nums">{formatDateTime(credential.consented_at)}</TableCell>
            <TableCell>
                {credential.can_revoke && credential.status === 'active' ? (
                    <RevokeButton credential={credential} />
                ) : (
                    credentialsText.unknown
                )}
            </TableCell>
        </TableRow>
    );
}

/** Enrolled credentials: metadata only — ciphertext, PIN and provider references never reach the browser. */
export default function CredentialsTable({ credentials }: { credentials: CredentialView[] }) {
    return (
        <SectionCard id="cred-table" title={t.title}>
            <Table caption={t.caption} captionHidden>
                <TableHead>
                    <TableRow>
                        {COLUMNS.map((label) => (
                            <TableHeaderCell key={label}>{label}</TableHeaderCell>
                        ))}
                    </TableRow>
                </TableHead>
                <TableBody>
                    {credentials.length === 0 ? (
                        <TableEmpty colSpan={COLUMNS.length}>{t.empty}</TableEmpty>
                    ) : (
                        credentials.map((c) => <CredentialRow key={c.id} credential={c} />)
                    )}
                </TableBody>
            </Table>
        </SectionCard>
    );
}
