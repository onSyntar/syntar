# Security policy

## Supported versions

No production version is supported yet. The `main` branch is an early Closed Beta candidate for isolated local testing.

## Reporting a vulnerability

Please use GitHub's private vulnerability reporting for this repository. Do not open a public issue containing exploit details, credentials, customer information, or infrastructure identifiers.

Include the affected revision, environment, reproduction steps, impact, and any proposed mitigation. Syntar will acknowledge reports as capacity allows; no bounty program or response-time guarantee is offered yet.

## Safety boundaries

- Never submit production secrets, enrollment codes, node credentials, private keys, customer data, or supplier information.
- Never test against systems you do not own or lack explicit authorization to assess.
- The Agent's Docker access is root-equivalent. Use an isolated, single-tenant test host.
- Rotating bearer credentials reduce long-lived exposure but are not machine certificates or hardware-backed identity. Protect the mode-0700 state directory and revoke/re-enroll a lost node.
- Runtime definitions are not enabled merely because they are contributed. They require separate supply-chain and lifecycle validation.
- Syntar will not request live payment details or remote shell access through an issue.

## Release supply chain

Use release assets only from this repository's GitHub Releases page. Verify both `SHA256SUMS` and the GitHub artifact attestation before installation. A valid checksum from an untrusted location is not proof of origin. Release archives remain Closed Beta candidates and do not remove the isolated-host requirement.
