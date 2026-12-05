import { Container, cx, type } from '../../components/site/ui';
import { InnerHero } from '../../components/site/sections';
import { firm, heroText } from '../../components/site/content';
import SiteLayout from '../../layouts/SiteLayout';
import { siteIdentityText } from '../../i18n/siteIdentity';

interface Controller {
    name: string;
    email: string | null;
    phone: string | null;
    uses_institutional_email: boolean;
}

export default function Privacy({ controller }: { controller: Controller | null }) {
    const email = controller?.uses_institutional_email ? firm.email : controller?.email;
    const phone = controller?.phone;
    return (
        <SiteLayout title="Política de Privacidade" description="Como o escritório trata os dados enviados pelo site.">
            <InnerHero title="Política de Privacidade" text={heroText.privacidade} />
            <article className="py-16 lg:py-24">
                <Container className="max-w-4xl">
                    <p className="mb-10 text-sm text-ink">Informações sobre o funcionamento atual deste site.</p>
                    <section className="mb-10">
                        <h2 className={cx(type.h5, 'mb-4 text-ink-strong')}>Quem recebe os dados</h2>
                        <p>
                            {controller
                                ? `${controller.name} recebe os dados enviados pelos formulários deste site.`
                                : 'O escritório recebe os dados enviados pelos formulários deste site.'}
                        </p>
                    </section>
                    <section className="mb-10">
                        <h2 className={cx(type.h5, 'mb-4 text-ink-strong')}>Assistente do site</h2>
                        <p>
                            Se você concluir a triagem no assistente, ele envia nome, e-mail, assunto e descrição para
                            que o escritório responda à solicitação. Esses dados são registrados como contato do tipo
                            lead. Os dados da triagem não são enviados ao provedor do modelo de linguagem.
                        </p>
                        <p className="mt-4">
                            O assistente só envia mensagens ao Gemini, serviço do Google, quando a chave do serviço e a
                            confirmação de uso da API paga estão ativadas pelo escritório. Se essa configuração estiver
                            desligada, nenhuma mensagem é enviada ao Google e o site orienta você a falar com a equipe.
                            Quando ativado, o servidor envia sua pergunta, as últimas mensagens da conversa e as
                            informações públicas deste site. No serviço pago, o Google pode conservar esse conteúdo por
                            55 dias para monitoramento de abuso e divulgações legais ou regulatórias obrigatórias.
                            Conteúdo sinalizado pode ser analisado por profissionais autorizados do Google. O
                            processamento e o armazenamento temporário podem ocorrer em países onde o Google ou seus
                            agentes operam, inclusive fora do Brasil. A base para essa transferência internacional é o
                            art. 33, II, “b”, da LGPD, com as cláusulas contratuais-padrão da Resolução CD/ANPD nº
                            19/2024 incorporadas aos termos de proteção de dados do Google, conforme a entidade
                            contratante e o fluxo de transferência aplicável. Registramos apenas metadados da chamada,
                            como modelo, uso, status e identificador técnico, sem guardar o texto da pergunta ou da
                            resposta na auditoria. Não cole detalhes de processos, senhas ou credenciais judiciais. Para
                            tratar de uma situação específica, use o botão “Prefiro falar com a equipe”.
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
                            do texto, a data, o canal, o endereço IP e a identificação informada pelo navegador.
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
                        </ul>
                    </section>
                    <section className="mb-10">
                        <h2 className={cx(type.h5, 'mb-4 text-ink-strong')}>Mapa e conteúdo externo</h2>
                        <p>
                            A página de contato exibe um mapa incorporado do Google. Ao abrir essa página, o navegador
                            carrega o mapa diretamente do Google, que recebe informações técnicas da conexão, como o
                            endereço IP, e pode usar cookies próprios. O Google trata esses dados conforme os termos e a
                            política de privacidade do serviço. O mesmo vale para o link que abre rotas no Google Maps.
                        </p>
                    </section>
                    <section className="mb-10">
                        <h2 className={cx(type.h5, 'mb-4 text-ink-strong')}>Sessão e segurança</h2>
                        <p>
                            O site usa um cookie técnico de sessão para manter dados temporários entre páginas e
                            respostas dos formulários. O identificador fica no navegador; os dados da sessão, como
                            mensagens de validação e confirmação, ficam no servidor. A sessão também dá suporte à
                            proteção contra envio forjado de formulários. Esse cookie não é usado para publicidade.
                        </p>
                    </section>
                    <section className="mb-10">
                        <h2 className={cx(type.h5, 'mb-4 text-ink-strong')}>Fontes do site</h2>
                        <p>
                            O navegador solicita as fontes usadas no site ao serviço Bunny Fonts. Para entregar os
                            arquivos, o serviço recebe informações técnicas da conexão, como o endereço IP.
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
