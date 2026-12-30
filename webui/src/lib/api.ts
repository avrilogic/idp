// The only place that makes clients. Pages import them from here.
import { Code, ConnectError, createClient, type Interceptor } from '@connectrpc/connect';
import { createConnectTransport } from '@connectrpc/connect-web';
import { goto } from '$app/navigation';
import { AddressService } from './gen/idp/v1/address_pb.js';
import { AgentService } from './gen/idp/v1/agent_pb.js';
import { FactorService } from './gen/idp/v1/factor_pb.js';
import { DeletionService } from './gen/idp/v1/deletion_pb.js';
import { HealthService } from './gen/idp/v1/health_pb.js';
import { JoinService } from './gen/idp/v1/join_pb.js';
import { LogService } from './gen/idp/v1/log_pb.js';
import { MeService } from './gen/idp/v1/me_pb.js';
import { MoveService } from './gen/idp/v1/move_pb.js';
import { NotificationService } from './gen/idp/v1/notification_pb.js';
import { OutpostService } from './gen/idp/v1/outpost_pb.js';
import { PairingService } from './gen/idp/v1/pairing_pb.js';
import { PeopleService } from './gen/idp/v1/people_pb.js';
import { ProgramService } from './gen/idp/v1/program_pb.js';
import { RecoveryService } from './gen/idp/v1/recovery_pb.js';
import { ReportService } from './gen/idp/v1/report_pb.js';
import { RightsService } from './gen/idp/v1/rights_pb.js';
import { MailService, SettingsService } from './gen/idp/v1/settings_pb.js';
import { SignInService } from './gen/idp/v1/signin_pb.js';
import { UpstreamService } from './gen/idp/v1/upstream_pb.js';
import { VisitService } from './gen/idp/v1/visit_pb.js';

// An expired session sends the browser to the sign-in page and back.
const signInAgain: Interceptor = (next) => async (req) => {
	try {
		return await next(req);
	} catch (err) {
		// These say it of a password.
		const signingIn = req.service === SignInService || req.service === MoveService;
		// The page asks this by itself, maybe while somebody fills in a form.
		const byItself = req.method === NotificationService.method.lookAtBell;
		if (ConnectError.from(err).code === Code.Unauthenticated && !signingIn && !byItself && location.pathname !== '/signin') {
			await goto('/signin?next=' + encodeURIComponent(location.pathname + location.search));
		}
		throw err;
	}
};

const transport = createConnectTransport({
	baseUrl: typeof location === 'undefined' ? 'http://localhost' : location.origin,
	interceptors: [signInAgain]
});

export const signIn = createClient(SignInService, transport);
export const me = createClient(MeService, transport);
export const factor = createClient(FactorService, transport);
export const people = createClient(PeopleService, transport);
export const program = createClient(ProgramService, transport);
export const move = createClient(MoveService, transport);
export const pairing = createClient(PairingService, transport);
export const outpost = createClient(OutpostService, transport);
export const rights = createClient(RightsService, transport);
export const join = createClient(JoinService, transport);
export const recovery = createClient(RecoveryService, transport);
export const address = createClient(AddressService, transport);
export const settings = createClient(SettingsService, transport);
export const mail = createClient(MailService, transport);
export const log = createClient(LogService, transport);
export const deletion = createClient(DeletionService, transport);
export const health = createClient(HealthService, transport);
export const upstream = createClient(UpstreamService, transport);
export const visit = createClient(VisitService, transport);
export const agent = createClient(AgentService, transport);
export const report = createClient(ReportService, transport);
export const notification = createClient(NotificationService, transport);

/** The message of a failed call, for a toast or an alert. */
export function errorText(err: unknown): string {
	const e = ConnectError.from(err);
	// The browser's own words for "no connection" help nobody.
	if (e.cause instanceof TypeError) return 'The server cannot be reached.';
	// The backend writes them like any program: without a capital.
	const text = e.rawMessage || 'something went wrong';
	return text[0]!.toUpperCase() + text.slice(1);
}

/** Whether the call wants the person to prove again that it is them. */
export function wantsProof(err: unknown): boolean {
	return ConnectError.from(err).metadata.has('idp-confirm');
}

/** The number under which this one call has to be confirmed, if it has to. */
export function actOf(err: unknown): string | null {
	return ConnectError.from(err).metadata.get('idp-act');
}

/** Whether somebody else changed the thing in the meantime. */
export function isStale(err: unknown): boolean {
	return ConnectError.from(err).code === Code.Aborted;
}
