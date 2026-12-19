import { Link } from '@inertiajs/react';

import CredentialReveal from '../CredentialReveal';
import type { Confidentiality } from '../CaseConfidentialityPanel';
import { sectionLabelClass } from './SecrecyLifting';

/** Court-portal credentials linked to the case, each revealed on demand (audited). */
export default function CaseCredentials({ credentials }: { credentials: Confidentiality['credentials'] }) {
    return (
        <div>
            <h3 className={sectionLabelClass}>Credenciais de portais</h3>
            {credentials.length === 0 ? (
                <p className="mt-2 text-sm text-foreground-muted">Nenhuma credencial vinculada a este caso.</p>
            ) : (
                <ul className="mt-2 divide-y divide-border">
                    {credentials.map((credential) => (
                        <li key={credential.id} className="py-2 text-sm">
                            <div className="flex items-center justify-between gap-2">
                                <span className="font-medium text-foreground">
                                    {credential.portal_name}
                                    {credential.court_ref && (
                                        <span className="ml-1 text-xs text-foreground-muted">
                                            ({credential.court_ref})
                                        </span>
                                    )}
                                </span>
                            </div>
                            <CredentialReveal credentialId={credential.id} portalName={credential.portal_name} />
                        </li>
                    ))}
                </ul>
            )}
            <Link
                href="/erp/juridico/cofre"
                className="ax-focus-ring mt-3 inline-block rounded-control text-sm text-foreground underline underline-offset-2 hover:text-primary"
            >
                Abrir o cofre
            </Link>
        </div>
    );
}
