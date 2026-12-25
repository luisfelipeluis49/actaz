import { Container, cx, type } from '../../components/site/ui';
import { InnerHero } from '../../components/site/InnerHero';
import { usePublicSite } from '../../components/site/publicSite';
import SiteLayout from '../../layouts/SiteLayout';
import { siteIdentityText } from '../../i18n/siteIdentity';

interface Controller {
    name: string;
    email: string | null;
    phone: string | null;
    institutional_email?: string | null;
}

interface AssistantTransfer {
    mechanism: string | null;
    destination_countries: string | null;
}

interface DpoContact {
    name: string | null;
    email: string | null;
    phone: string | null;
}

export default function Privacy({
    controller,
    dpo,
    assistantEnabled,
    assistantTransfer,
}: {
    controller: Controller | null;
    dpo: DpoContact | null;
    assistantEnabled: boolean;
    assistantTransfer: AssistantTransfer | null;
}) {
    const { enabled, address } = usePublicSite();
    const email = controller?.email ?? controller?.institutional_email;
    const phone = controller?.phone;
    return (
        <SiteLayout title="Política de Privacidade" description="Como o escritório trata os dados enviados pelo site.">
            <InnerHero
                title="Política de Privacidade"
                text="Saiba como o escritório usa os dados que você envia pelo site e quais serviços externos são carregados nas páginas."
            />
            <article className="py-16 lg:py-24">
                <Container className="max-w-4xl">
                    <p className="mb-10 text-sm text-ink">Informações sobre o funcionamento atual deste site.</p>
                    {!enabled && (
                        <p className="mb-10">
                            No momento, as páginas públicas, os formulários e o assistente deste site estão desligados.
                            Continuam em funcionamento o Portal do Cliente e o acesso da equipe.
                        </p>
                    )}
                    <section className="mb-10">
                        <h2 className={cx(type.h5, 'mb-4 text-ink-strong')}>Quem recebe os dados</h2>
                        <p>
                            {controller
                                ? `${controller.name} recebe os dados enviados pelos formulários deste site.`
                                : 'O escritório recebe os dados enviados pelos formulários deste site.'}
                        </p>
                        {dpo && (dpo.name || dpo.email || dpo.phone) && (
                            <p className="mt-4 text-sm text-ink">
                                Encarregado pelo tratamento de dados (DPO):{' '}
                                {[dpo.name, dpo.email, dpo.phone].filter(Boolean).join(' · ')}
                            </p>
                        )}
                    </section>
                    <section className="mb-10">
                        <h2 className={cx(type.h5, 'mb-4 text-ink-strong')}>Assistente do site</h2>
                        <p>
                            {assistantEnabled
                                ? siteIdentityText.assistantPrivacy.enabled
                                : siteIdentityText.assistantPrivacy.disabled}
                        </p>
                        <p className="mt-4">
                            {siteIdentityText.assistantPrivacy.disclosureLead}{' '}
                            {siteIdentityText.assistantPrivacy.content} {siteIdentityText.assistantPrivacy.processor}{' '}
                            {siteIdentityText.assistantPrivacy.destination}{' '}
                            {assistantTransfer?.destination_countries
                                ? siteIdentityText.assistantPrivacy.destinationConfigured +
                                  ' ' +
                                  assistantTransfer.destination_countries +
                                  '.'
                                : siteIdentityText.assistantPrivacy.destinationMissing}{' '}
                            {assistantTransfer?.mechanism
                                ? siteIdentityText.assistantPrivacy.transfer +
                                  ' ' +
                                  siteIdentityText.assistantSettings.mechanismOption
                                : siteIdentityText.assistantPrivacy.transferMissing}{' '}
                            {siteIdentityText.assistantPrivacy.audit} {siteIdentityText.assistantPrivacy.warning}
                        </p>
                        <p className="mt-4 text-sm">
                            {siteIdentityText.assistantPrivacy.sources}{' '}
                            <a className="underline" href="https://ai.google.dev/gemini-api/terms">
                                {siteIdentityText.assistantPrivacy.paidTermsLink}
                            </a>
                            {' · '}
                            <a className="underline" href="https://business.safety.google/processorterms/">
                                {siteIdentityText.assistantPrivacy.processorTermsLink}
                            </a>
                            {' · '}
                            <a className="underline" href="https://datacenters.google/locations/">
                                {siteIdentityText.assistantPrivacy.destinationLocationsLink}
                            </a>
                            {' · '}
                            <a
                                className="underline"
                                href="https://www.gov.br/anpd/pt-br/acesso-a-informacao/institucional/atos-normativos/regulamentacoes_anpd/resolucao-cd-anpd-no-19-de-23-de-agosto-de-2024"
                            >
                                {siteIdentityText.assistantPrivacy.anpdResolutionLink}
                            </a>
                        </p>
                    </section>
                    <section className="mb-10">
                        <h2 className={cx(type.h5, 'mb-4 text-ink-strong')}>Dados enviados pelos formulários</h2>
                        <p>
                            No formulário de contato, solicitamos nome, sobrenome, telefone e e-mail; a mensagem é
                            opcional. No agendamento, solicitamos nome, e-mail, telefone, área de atuação, data e
                            horário; a mensagem é opcional. Os campos são usados para receber e responder a solicitação
                            e ficam registrados como contato no sistema do escritório.
                        </p>
                        <p className="mt-4">
                            O escritório usa os dados da solicitação para tomar providências preliminares ao
                            atendimento, a seu pedido (LGPD, art. 7º, V). O formulário pede que você confirme a leitura
                            deste aviso.
                        </p>
                    </section>
                    <section className="mb-10">
                        <h2 className={cx(type.h5, 'mb-4 text-ink-strong')}>Autorizações opcionais</h2>
                        <p>
                            Você pode autorizar separadamente o tratamento de dados sensíveis indispensáveis à sua
                            solicitação (LGPD, art. 11, I) e o recebimento de informações e novidades por e-mail (LGPD,
                            art. 7º, I). Para comprovar cada autorização, o escritório guarda sua finalidade, a versão
                            do texto, a data e o canal.
                        </p>
                        <p className="mt-4">
                            Para revogar uma autorização a qualquer momento, sem custo, indique ao escritório qual
                            autorização deseja revogar.
                            {email && (
                                <>
                                    {' '}
                                    {siteIdentityText.sendRevocation}{' '}
                                    <a
                                        className="underline [overflow-wrap:anywhere]"
                                        href={`mailto:${email.split('@').map(encodeURIComponent).join('@')}`}
                                    >
                                        {email}
                                    </a>
                                    .
                                </>
                            )}
                            {phone && (
                                <>
                                    {' '}
                                    {siteIdentityText.callRevocation}{' '}
                                    <a className="underline" href={`tel:${phone}`}>
                                        {phone}
                                    </a>
                                    .
                                </>
                            )}
                            {!email && !phone && <> {siteIdentityText.fallbackRevocation}</>}
                        </p>
                    </section>
                    <section className="mb-10">
                        <h2 className={cx(type.h5, 'mb-4 text-ink-strong')}>Endereço IP e navegador</h2>
                        <p>
                            Quando você marca uma autorização opcional em um formulário deste site, o escritório guarda
                            também, de forma cifrada, o endereço IP da sua conexão e a identificação informada pelo
                            navegador. Eles servem para a segurança do site, a proteção contra robôs e fraudes e a
                            auditoria técnica.
                        </p>
                        <p className="mt-4">
                            A base legal é o legítimo interesse do escritório (LGPD, art. 7º, IX, e art. 10), e não o
                            seu consentimento. Esses dois dados são apagados seis meses depois do envio; o registro da
                            autorização permanece. Eles podem ser guardados por mais tempo, com outra base legal, quando
                            fizerem parte de um incidente de segurança ou ato ilícito em apuração, ou forem prova de um
                            contrato.
                        </p>
                        <p className="mt-4">
                            Você pode se opor a esse uso se entender que ele descumpre a LGPD (art. 18, § 2º), pelos
                            canais indicados em «Seus direitos».
                        </p>
                    </section>
                    <section className="mb-10">
                        <h2 className={cx(type.h5, 'mb-4 text-ink-strong')}>Seus direitos</h2>
                        <p>
                            Você pode exercer os direitos previstos nos arts. 17 e 18 da LGPD por estes canais de
                            privacidade:
                        </p>
                        <ul className="mt-3 list-disc pl-6">
                            {email && (
                                <li>
                                    <a
                                        className="underline [overflow-wrap:anywhere]"
                                        href={`mailto:${email.split('@').map(encodeURIComponent).join('@')}`}
                                    >
                                        {email}
                                    </a>
                                </li>
                            )}
                            {phone && (
                                <li>
                                    <a className="underline" href={`tel:${phone}`}>
                                        {phone}
                                    </a>
                                </li>
                            )}
                            {!email && !phone && <li>{siteIdentityText.fallbackRevocation}</li>}
                            {enabled ? (
                                <li>
                                    <a className="underline" href="/contato">
                                        Formulário de contato do escritório
                                    </a>{' '}
                                    (ou, para clientes com acesso ativo, pela área «Meus dados» no Portal do Cliente).
                                </li>
                            ) : (
                                <li>Para clientes com acesso ativo, a área «Meus dados» no Portal do Cliente.</li>
                            )}
                            <li>{siteIdentityText.assistantPrivacy.petition}</li>
                        </ul>
                    </section>
                    {address && (
                        <section className="mb-10">
                            <h2 className={cx(type.h5, 'mb-4 text-ink-strong')}>Mapa e conteúdo externo</h2>
                            <p>
                                A página de contato exibe um mapa incorporado do Google. Ao abrir essa página, o
                                navegador carrega o mapa diretamente do Google, que recebe informações técnicas da
                                conexão, como o endereço IP, e pode usar cookies próprios. O Google trata esses dados
                                conforme os termos e a política de privacidade do serviço. O mesmo vale para o link que
                                abre rotas no Google Maps.
                            </p>
                        </section>
                    )}
                    <section className="mb-10">
                        <h2 className={cx(type.h5, 'mb-4 text-ink-strong')}>Sessão e segurança</h2>
                        <p>
                            O site usa um cookie técnico de sessão para manter dados temporários entre páginas e
                            respostas dos formulários. O identificador fica no navegador; os dados da sessão, como
                            mensagens de validação e confirmação, ficam no servidor. A sessão também dá suporte à
                            proteção contra envio forjado de formulários. Esse cookie não é usado para publicidade.
                        </p>
                        <p className="mt-4">
                            Junto da sessão, o servidor registra o endereço IP e a identificação do navegador, para a
                            segurança do site, com base no legítimo interesse do escritório (LGPD, art. 7º, IX). Esse
                            registro é apagado no máximo cerca de um dia depois que a sessão expira.
                        </p>
                    </section>
                    <section className="mb-10">
                        <h2 className={cx(type.h5, 'mb-4 text-ink-strong')}>Fontes do site</h2>
                        <p>
                            As fontes são entregues pelo próprio site. O navegador não as solicita a nenhum serviço
                            externo.
                        </p>
                    </section>
                    <section className="mb-10">
                        <h2 className={cx(type.h5, 'mb-4 text-ink-strong')}>Preferências salvas no navegador</h2>
                        <p>
                            Este site usa o armazenamento local do navegador apenas para lembrar que você fechou o aviso
                            de cookies. O assistente mantém a conversa e a triagem em andamento apenas na memória da
                            página; seus dados não são salvos nesse armazenamento.
                        </p>
                    </section>
                </Container>
            </article>
        </SiteLayout>
    );
}
