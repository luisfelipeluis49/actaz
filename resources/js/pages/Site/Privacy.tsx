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
                            Para responder às perguntas, o servidor do escritório envia a pergunta e as últimas
                            mensagens da conversa ao Gemini, modelo de linguagem do Google, junto com as informações
                            públicas deste site. Na configuração de produção, o escritório usa a API paga do Gemini com
                            faturamento ativo. Nesse serviço, o Google não usa perguntas e respostas para melhorar seus
                            produtos, mas pode conservá-las por 55 dias para prevenção de abuso e exigências legais. Se
                            um conteúdo for sinalizado por esses controles, profissionais autorizados do Google podem
                            analisá-lo. O conteúdo pode ser processado ou armazenado temporariamente em países onde o
                            Google ou seus agentes operam, inclusive fora do Brasil. O escritório adota os termos de
                            processamento de dados do Google e as cláusulas-padrão brasileiras aplicáveis à
                            transferência internacional, conforme a LGPD e a Resolução CD/ANPD nº 19/2024. Para o Google
                            Cloud Brasil, isso inclui as cláusulas-padrão para transferências do Google a
                            subprocessadores; se o contrato identificar uma entidade Google estrangeira como
                            destinatária, aplica-se a cláusula controlador-operador correspondente. O escritório
                            registra cada pergunta, resposta e modelo para controle de qualidade e auditoria. Não
                            escreva dados pessoais, informações sigilosas ou detalhes de processo no assistente; para
                            isso, use o botão “Prefiro falar com a equipe”.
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
