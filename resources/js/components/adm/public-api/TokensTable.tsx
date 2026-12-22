import { useState } from 'react';

import { formatEpochBR, publicApiText } from '../../../i18n/publicApi';
import {
    Badge,
    type BadgeTone,
    Button,
    EmptyState,
    Table,
    TableBody,
    TableCell,
    TableHead,
    TableHeaderCell,
    TableRow,
} from '../../ui';
import { ConfirmDialog } from './ConfirmDialog';
import type { TokenRow } from './types';
import { useSubmit } from './useSubmit';

const t = publicApiText.tokens;

export type TokenStatus = 'active' | 'expired' | 'revoked';

export function tokenStatus(token: TokenRow, nowMs: number = Date.now()): TokenStatus {
    if (token.revoked_at !== null) return 'revoked';
    return token.expires_at * 1000 <= nowMs ? 'expired' : 'active';
}

const STATUS_TONE: Record<TokenStatus, BadgeTone> = { active: 'success', expired: 'warning', revoked: 'danger' };

type Pending = { kind: 'rotate' | 'revoke'; token: TokenRow } | null;

/** PAT list. `showOwner` (administrators see every member's tokens) adds a "Seu token / Outro membro" badge. */
export function TokensTable({ tokens, showOwner }: { tokens: TokenRow[]; showOwner: boolean }) {
    const [pending, setPending] = useState<Pending>(null);
    const { submit, processing, errors, setErrors } = useSubmit();
    const close = () => {
        setPending(null);
        setErrors({});
    };
    const confirm = () => {
        if (!pending) return;
        const { kind, token } = pending;
        if (kind === 'rotate') submit('post', `/adm/api/tokens/${token.id}/rotate`, {}, close);
        else submit('delete', `/adm/api/tokens/${token.id}`, {}, close);
    };
    return (
        <>
            {tokens.length === 0 ? (
                <EmptyState title={t.empty} />
            ) : (
                <Table caption={t.title} captionHidden>
                    <TokenHeader />
                    <TableBody>
                        {tokens.map((token) => (
                            <TokenTableRow key={token.id} token={token} showOwner={showOwner} onAction={setPending} />
                        ))}
                    </TableBody>
                </Table>
            )}
            <TokenConfirm
                pending={pending}
                processing={processing}
                error={errors.token}
                onConfirm={confirm}
                onClose={close}
            />
        </>
    );
}

function TokenHeader() {
    return (
        <TableHead>
            <tr>
                {t.columns.map((label) => (
                    <TableHeaderCell key={label}>{label}</TableHeaderCell>
                ))}
            </tr>
        </TableHead>
    );
}

type RowProps = {
    token: TokenRow;
    showOwner: boolean;
    onAction: (next: Pending) => void;
};

function TokenTableRow({ token, showOwner, onAction }: RowProps) {
    const status = tokenStatus(token);
    return (
        <TableRow data-token-id={token.id}>
            <TableCell className="min-w-40">
                <span className="block font-medium text-foreground">{token.name}</span>
                {showOwner && (
                    <Badge tone={token.is_owner ? 'info' : 'neutral'} className="mt-1">
                        {token.is_owner ? t.yours : t.otherMember}
                    </Badge>
                )}
            </TableCell>
            <TableCell className="font-mono text-sm">{token.token_prefix}</TableCell>
            <TableCell className="min-w-40">
                <KeyBadges keys={token.scopes} />
            </TableCell>
            <TableCell>
                <Badge tone={STATUS_TONE[status]} dot data-status={status}>
                    {publicApiText.tokenStatus[status]}
                </Badge>
            </TableCell>
            <TableCell className="min-w-48">
                <TokenDates token={token} />
            </TableCell>
            <TableCell>
                <TokenActions token={token} onAction={onAction} />
            </TableCell>
        </TableRow>
    );
}

export function KeyBadges({ keys }: { keys: string[] }) {
    return (
        <ul className="flex flex-wrap gap-1">
            {keys.map((key) => (
                <li key={key}>
                    <Badge tone="neutral" className="font-mono">
                        {key}
                    </Badge>
                </li>
            ))}
        </ul>
    );
}

function TokenDates({ token }: { token: TokenRow }) {
    const rows: [string, string][] = [
        [t.created, formatEpochBR(token.created_at)],
        [t.lastUsed, token.last_used_at === null ? t.never : formatEpochBR(token.last_used_at)],
        [t.expiresAt, formatEpochBR(token.expires_at)],
    ];
    return (
        <dl className="grid grid-cols-[auto_1fr] gap-x-2 text-sm">
            {rows.map(([label, value]) => (
                <div key={label} className="contents">
                    <dt className="text-foreground-muted">{label}</dt>
                    <dd className="text-foreground tabular-nums">{value}</dd>
                </div>
            ))}
        </dl>
    );
}

function TokenActions({ token, onAction }: { token: TokenRow; onAction: (next: Pending) => void }) {
    if (token.revoked_at !== null) return <span className="text-sm text-foreground-muted">—</span>;
    return (
        <div className="flex flex-wrap gap-2">
            {token.is_owner && (
                <Button
                    size="sm"
                    variant="secondary"
                    data-action="rotate"
                    onClick={() => onAction({ kind: 'rotate', token })}
                >
                    {t.rotate}
                    <span className="sr-only"> {token.name}</span>
                </Button>
            )}
            <Button size="sm" variant="danger" data-action="revoke" onClick={() => onAction({ kind: 'revoke', token })}>
                {t.revoke}
                <span className="sr-only"> {token.name}</span>
            </Button>
        </div>
    );
}

type ConfirmProps = {
    pending: Pending;
    processing: boolean;
    error?: string;
    onConfirm: () => void;
    onClose: () => void;
};

function TokenConfirm({ pending, ...rest }: ConfirmProps) {
    const rotate = pending?.kind === 'rotate';
    return (
        <ConfirmDialog
            open={pending !== null}
            title={rotate ? t.rotateTitle : t.revokeTitle}
            body={rotate ? t.rotateBody : t.revokeBody}
            confirmLabel={rotate ? t.rotate : t.revoke}
            tone={rotate ? 'primary' : 'danger'}
            {...rest}
        />
    );
}
