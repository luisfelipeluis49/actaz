import { Card } from '@/components/ui';

import { formatIsoDateBR } from '../../i18n/cases';
import CaseCredentials from './cases/CaseCredentials';
import ErasureRequest from './cases/ErasureRequest';
import { AccessLog, AddMemberForm, MemberList, StrictSealBox } from './cases/SealedAccess';
import SecrecyLifting from './cases/SecrecyLifting';
import SealedBadge from './SealedBadge';

export { RELEASE_QUESTION } from './cases/SecrecyLifting';

/** Props built by `law::confidentiality::for_case` (#28, #99). */
export interface Confidentiality {
    is_sealed: boolean;
    strict_seal: boolean;
    can_manage_strict: boolean;
    strict_needs_membership: boolean;
    views: { user_name: string | null; surface: string; viewed_at: string }[];
    can_manage_members: boolean;
    members: { user_id: number; name: string; added_at: string }[];
    candidates: { id: number; name: string }[];
    can_view_credentials: boolean;
    can_manage_credentials: boolean;
    credentials: { id: number; portal_name: string; court_ref: string | null }[];
    /** Lifting the secrecy (#105): the decision's date, once recorded. */
    secrecy_lifted_on: string | null;
    can_lift_secrecy: boolean;
    can_handle_erasure: boolean;
    /** Last day of the 5-year retention period, once the case was finally archived. */
    retention_until: string | null;
}

/** The sealed-case block: badge, who may see it, strict secrecy, lifting, allow-list and the access log. */
function SealedSection({ caseId, c }: { caseId: number; c: Confidentiality }) {
    return (
        <div className="mb-6">
            <SealedBadge />
            <p className="mt-2 text-sm text-foreground-muted">
                {c.strict_seal
                    ? 'Sigilo estrito: só os membros abaixo e os administradores do escritório veem este processo (art. 189, § 1º, do CPC). Os acessos ficam registrados.'
                    : 'Só os membros abaixo, os sócios (perfil com gestão de sigilo) e os administradores veem este processo (art. 189, § 1º, do CPC).'}
            </p>
            {(c.can_manage_strict || c.strict_needs_membership) && (
                <StrictSealBox caseId={caseId} strictSeal={c.strict_seal} canManage={c.can_manage_strict} />
            )}
            {c.can_lift_secrecy && <SecrecyLifting caseId={caseId} liftedOn={c.secrecy_lifted_on} />}
            <MemberList caseId={caseId} members={c.members} canManage={c.can_manage_members} />
            {c.can_manage_members && c.candidates.length > 0 && (
                <AddMemberForm caseId={caseId} candidates={c.candidates} />
            )}
            <AccessLog views={c.views} />
        </div>
    );
}

/**
 * Dossier panel: the sealed case's allow-list (Art. 189 §1 CPC), strict secrecy and view log (#99), and the case's
 * court credentials.
 */
export default function CaseConfidentialityPanel({
    caseId,
    confidentiality: c,
}: {
    caseId: number;
    confidentiality: Confidentiality;
}) {
    if (!c.is_sealed && !c.can_view_credentials && !c.can_handle_erasure && !c.secrecy_lifted_on) {
        return null;
    }

    return (
        <Card as="section" aria-labelledby="case-confidentiality" className="p-6">
            <h2 id="case-confidentiality" className="mb-4 font-serif text-xl text-foreground">
                Sigilo e credenciais
            </h2>
            {c.is_sealed && <SealedSection caseId={caseId} c={c} />}
            {!c.is_sealed && c.secrecy_lifted_on && (
                <p className="mb-6 text-sm text-foreground-muted">
                    Segredo de justiça levantado por decisão de {formatIsoDateBR(c.secrecy_lifted_on)}; processo
                    liberado para o escritório.
                </p>
            )}
            {c.can_view_credentials && <CaseCredentials credentials={c.credentials} />}
            {c.can_handle_erasure && <ErasureRequest caseId={caseId} retentionUntil={c.retention_until} />}
        </Card>
    );
}
