# Product Requirements Document — BJJ Platform

**Version:** 1.0  
**Status:** Draft for approval  
**Release:** Minimum Viable Product (MVP)

## 1. Product Overview

The BJJ Platform is a web application designed to connect Brazilian Jiu-Jitsu gyms with their athletes through recorded training footage.

The platform enables gym owners to distribute training recordings to authorized members, allowing athletes to extract footage of their own training sessions, build personal video libraries, study their performance, and track their development.

The platform will initially support manual footage uploads, with automatic CCTV ingestion and intelligent video processing capabilities introduced in future releases.

## 2. Problem Statement — WHAT

Brazilian Jiu-Jitsu athletes often lack convenient access to footage of their training sessions. This limits their ability to review techniques, identify mistakes, study opponents, and evaluate their progress.

Many gyms already possess recording infrastructure, including CCTV systems and other cameras. However, distributing relevant training footage to individual athletes is often inconvenient, time-consuming, and difficult to manage securely.

There is a need for a centralized platform that bridges the gap between gym recording infrastructure and individual athletes while simplifying footage distribution, access management, and personal video extraction.

## 3. Business Value — WHY

### Value for Athletes

- Access footage of their training sessions.
- Review techniques and identify areas for improvement.
- Build a personal library of training footage.
- Track development over time.
- Download footage for personal use.
- Share training experiences through future sharing capabilities.

### Value for Gym Owners

- Provide additional value to gym memberships.
- Improve athlete engagement and development.
- Utilize existing recording infrastructure.
- Reduce the manual effort required to distribute training footage.
- Differentiate their gym from competitors.

### Business Model

The platform will initially be free to encourage adoption and validate product demand.

A subscription-based business model will be introduced in the future. Subscription pricing, tiers, storage allocations, and billing functionality remain deferred.

## 4. Target Users

### Gym Owners and Administrators

Individuals responsible for managing gyms, memberships, training recordings, and footage availability.

### Athletes

Individuals who train at one or more gyms and want to access, extract, save, and study their personal training footage.

A single user account may function as both an athlete and a gym administrator, depending on their membership and permissions within each gym.

## 5. Product Objectives

- Simplify the distribution of gym training footage.
- Provide secure access to footage for authorized gym members.
- Enable athletes to extract their own training footage without requiring external editing software.
- Establish personal video libraries independent of continued gym membership.
- Provide a foundation for future automated footage ingestion and AI-assisted video processing.
- Deliver a scalable and cost-conscious platform capable of supporting multiple gyms.

## 6. Functional Requirements

### FR-01: Account Management

- Users must be able to register an account.
- Users must be able to authenticate and log out securely.
- Users must be able to recover access to their accounts.
- Users must be able to manage their account information.
- Users must be able to delete their accounts.
- Personal footage must be removed when its owner's account is deleted.

### FR-02: Gym Management

- Any registered user must be able to create a gym.
- Gyms must support multiple administrators.
- Gym administrators must be able to manage gym information.
- Gym administrators must be able to invite athletes to join their gym.
- Athletes must be able to accept or decline invitations.
- Athletes must be able to belong to multiple gyms simultaneously.
- Athletes must be able to leave gyms.
- Gym administrators must be able to remove members.
- Gym-specific administrative permissions must be enforced.

### FR-03: Class Footage Management

- Gym administrators must be able to manually upload training recordings.
- Gym administrators must be able to associate recordings with training sessions.
- Gym administrators must be able to view upload and processing statuses.
- Gym administrators must be able to publish footage for authorized members.
- Gym administrators must be able to remove footage before its automatic expiration.
- Authorized gym members must be able to browse and play available training footage.
- Members must be able to access available footage recorded before they joined the gym.
- Original training footage must automatically expire after 14 days.
- Users who leave or are removed from a gym must lose access to that gym's original training footage.

Automatic ingestion from CCTV systems and other recording infrastructure will be introduced in a future release.

### FR-04: Personal Footage Extraction

- Athletes must be able to select an available training recording.
- Athletes must be able to play, pause, and seek through recordings.
- Athletes must be able to select the start and end timestamps of their training footage.
- Athletes must be able to define a spatial crop containing their training activity.
- Athletes must be able to submit their selected footage for processing.
- Athletes must be able to view processing status.
- Athletes must be able to retry failed processing operations where appropriate.
- Successfully processed footage must be available in the athlete's personal video library.

Advanced video editing and automated cropping are outside the initial MVP scope.

### FR-05: Personal Footage Management

- Athletes must have a personal video library associated with their account.
- Athletes must be able to browse and play their extracted footage.
- Athletes must be able to download their personal footage.
- Athletes must be able to delete their personal footage.
- Athletes must retain access to previously extracted footage after leaving or being removed from a gym.
- Personal footage must remain independent of the original recording's 14-day retention period.
- Personal footage must be subject to storage limits.

Specific storage allocations and storage limit enforcement policies will be determined during future feature planning.

### FR-06: Privacy and Access Control

- Original gym recordings must only be accessible to authorized users.
- Administrative operations must be restricted to authorized gym administrators.
- Personal footage must be private by default and accessible only to its owner.
- Membership termination must revoke access to original gym recordings without removing previously extracted personal footage.
- Gym owners are responsible for obtaining appropriate recording and distribution consent from their members.
- The platform must support appropriate footage removal and privacy complaint handling.

Detailed consent, reporting, and privacy complaint workflows will be determined before public release.

## 7. Nonfunctional Requirements

### NFR-01: Security

- Authentication and authorization must protect user accounts and resources.
- Users must not access another user's private footage without authorization.
- Gym footage must be isolated according to gym membership and permissions.
- Sensitive information and credentials must be protected.

### NFR-02: Performance

- Video processing must not block normal application usage.
- Users must be able to continue using the platform while background processing occurs.
- Video playback and navigation must provide a responsive user experience.

Specific performance targets will be established based on business requirements and measured application behavior.

### NFR-03: Scalability

- The platform must support multiple gyms and athletes.
- Backend capacity must support horizontal scaling.
- Video processing workers must be independently scalable.
- The platform must support concurrent uploads and video processing operations.

### NFR-04: Reliability

- Failed uploads and video processing operations must support appropriate recovery and retries.
- Processing failures must not compromise unrelated application functionality.
- Users must receive meaningful feedback regarding operation status and failures.
- Stored footage and associated metadata must remain consistent.

### NFR-05: Usability

- The initial product must be a responsive web application.
- The application must support desktop and mobile browsers.
- Gym management, footage uploading, and personal footage extraction must be straightforward.
- Users should not require technical knowledge or external video editing software to extract their training footage.

### NFR-06: Privacy and Data Retention

- Original gym recordings must automatically expire after 14 days.
- Personal footage must remain available independently of original recording expiration and gym membership, subject to applicable storage and removal policies.
- Account deletion must remove the associated personal footage.
- Access restrictions and data retention policies must be consistently enforced.

### NFR-07: Maintainability

- The platform must support incremental feature development.
- Business capabilities must remain appropriately separated.
- The application must support future integrations without requiring significant changes to unrelated functionality.
- Meaningful observability and automated testing must accompany feature development.

### NFR-08: Cost Efficiency

- Infrastructure usage must remain cost-conscious during development and early adoption.
- Original footage retention must limit unnecessary storage accumulation.
- Video processing capacity must scale according to demand.
- Resource consumption must be measurable to inform future pricing and storage policies.

## 8. Primary User Workflows

### Gym Onboarding

1. A user registers an account.
2. The user creates a gym.
3. The gym administrator invites athletes.
4. Athletes accept invitations and become gym members.

### Training Footage Distribution

1. A gym administrator records or obtains training footage.
2. The administrator manually uploads the recording.
3. The platform prepares the recording for playback.
4. The administrator publishes the footage.
5. Authorized gym members browse and access the recording.
6. The original recording automatically expires after 14 days unless removed earlier.

### Personal Footage Extraction

1. An athlete accesses an available gym recording.
2. The athlete locates their training session.
3. The athlete selects the desired start and end timestamps.
4. The athlete defines the desired spatial crop.
5. The athlete submits the footage for processing.
6. The platform processes the requested video asynchronously.
7. The processed footage becomes available in the athlete's personal library.
8. The athlete reviews or downloads the footage.

### Gym Membership Termination

1. An athlete leaves a gym or is removed by an administrator.
2. The platform revokes access to that gym's original recordings.
3. Previously extracted personal footage remains available in the athlete's account.

## 9. MVP Scope

The MVP must deliver the complete workflow connecting gym administrators, training recordings, and athletes.

Included capabilities:

- User registration and authentication.
- Account management.
- Gym creation and administration.
- Gym invitations and membership management.
- Multiple gym memberships.
- Manual training footage uploads.
- Authorized footage browsing and playback.
- Automatic 14-day original footage retention.
- Temporal and spatial video cropping.
- Asynchronous video processing.
- Personal video libraries.
- Personal footage playback, downloading, and deletion.
- Responsive web interface.
- Required security, reliability, testing, and observability capabilities.

## 10. Out of Scope for MVP

The following capabilities are reserved for future releases:

- Automatic CCTV footage ingestion.
- AI-assisted athlete and roll detection.
- Automated video cropping and tracking.
- Advanced video editing.
- Advanced private and public sharing capabilities.
- Native iOS and Android applications.
- Subscription billing and payment processing.
- Advanced athlete performance analytics.

Future capabilities must not introduce unnecessary complexity into the initial implementation.

## 11. Development Milestones — WHEN

Development will follow milestone-based progression rather than fixed delivery dates.

| Milestone | Deliverable | Completion criteria |
|---|---|---|
| M1: Project Foundation | Repository, application scaffolding, development environments, and foundational infrastructure | Development can proceed using established architecture and engineering standards. |
| M2: Account Management | Authentication and account functionality | Users can register, authenticate, and manage their accounts. |
| M3: Gym Management | Gym creation, administration, invitations, and memberships | Administrators can manage gyms and athletes can join multiple gyms. |
| M4: Class Footage Management | Manual uploading, publishing, playback, and retention | Administrators can distribute recordings securely to gym members. |
| M5: Personal Footage Extraction | Video selection, cropping, and background processing | Athletes can successfully extract footage from gym recordings. |
| M6: Personal Footage Management | Personal video libraries and footage management | Athletes can save, review, download, and delete extracted footage. |
| M7: MVP Release | Integrated testing, security validation, and deployment | All MVP success criteria are satisfied. |

Feature-specific planning will establish dependencies, implementation details, and measurable acceptance criteria for each milestone.

## 12. MVP Success Criteria

The MVP is considered successful when:

- A registered user can create a gym.
- Gym administrators can invite athletes and manage memberships.
- Athletes can join multiple gyms.
- Gym administrators can upload and publish training recordings.
- Authorized athletes can access available gym footage.
- Unauthorized users cannot access protected recordings.
- Athletes can select timestamps and spatial crops from training footage.
- The platform can successfully process and save extracted footage.
- Athletes can review and download their saved footage.
- Athletes retain extracted footage after leaving a gym.
- Original gym recordings automatically expire according to the 14-day retention policy.
- The complete workflow operates through the responsive web application.

## 13. Risks and Mitigation Strategies

| Risk | Mitigation |
|---|---|
| High video storage costs | Enforce 14-day original footage retention and establish personal storage limits. |
| High video processing costs | Independently scale video processing workers according to demand. |
| Recording and distribution privacy concerns | Require gym owners to obtain appropriate consent and enforce platform access controls and removal policies. |
| Large video upload failures | Support reliable upload mechanisms and appropriate failure recovery. |
| Unauthorized footage access | Enforce authentication, gym membership, and resource-level authorization. |
| Inconsistent CCTV infrastructure | Defer automatic CCTV integrations until after MVP. |
| Excessive infrastructure costs | Prioritize cost-efficient services and monitor resource consumption. |
| Scope expansion | Maintain explicit MVP boundaries and defer nonessential functionality. |
| Poor athlete adoption | Prioritize a simple footage extraction and playback experience. |

## 14. Assumptions

- Participating gyms possess or can obtain suitable recording equipment.
- Gym administrators can obtain training recordings for manual upload.
- Gyms have appropriate permission to record and distribute training footage.
- Athletes have access to internet-connected devices capable of video playback.
- Gym administrators are willing to invite and manage their members through the platform.
- Athletes find reviewing personal training footage valuable.
- Manual footage ingestion is sufficient to validate the initial product.
- The initial platform can operate without subscription revenue while validating demand.

## 15. Constraints

- The initial product will be delivered as a web application.
- Development and infrastructure costs must remain manageable.
- Original gym recordings are subject to a 14-day retention period.
- Personal footage storage must eventually be limited.
- MVP functionality must not depend on AI-based video processing.
- Automatic CCTV integration must not block MVP delivery.
- Development must follow the established architectural and engineering standards.

## 16. Deferred Product Decisions

The following decisions will be addressed when relevant requirements are better understood:

- Personal storage quotas.
- Maximum recording duration and upload size.
- Supported video formats and output quality.
- Detailed spatial cropping behavior.
- Subscription pricing and tiers.
- Sharing permissions and sharing mechanisms.
- Notification preferences and delivery channels.
- Detailed privacy complaint and consent workflows.
- Quantitative performance and reliability objectives.
- Automatic CCTV ingestion requirements.
- AI-assisted footage extraction requirements.

## 17. Related Documentation

- `docs/ARCHITECTURE.md` — Technical system design and implementation architecture.
- `AGENTS.md` — Mandatory architectural and engineering constraints.
- `docs/TESTING.md` — Testing strategy and quality standards.
- `docs/adr/` — Architectural decision records.

This PRD serves as the product-level source of truth. Feature-specific requirements and technical implementation plans must remain consistent with its objectives, requirements, and MVP boundaries.

Changes to product scope or established requirements require approval before implementation.