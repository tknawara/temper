------------------------ MODULE SubmissionProof ------------------------
EXTENDS Submission, TLAPS
\* Environmental assumptions: nonempty sets, positive finite machine bounds,
\* and disabled deliberate faults. No safety theorem is assumed.
THEOREM Initialization == Parameters /\ Init => Invariant
BY SMT DEF Parameters, Init, Invariant, TypeOK, CompletionSafety, AtMostOnce, IdentitySafety, RecoverySafety, PreparedSafety, ObjectSafety, CountSafety, Eligible, Receipt, Phases

THEOREM PreparePreserves == ASSUME Parameters, Invariant, NEW a \in Actors, Prepare(a) PROVE Invariant'
BY SMT DEF Parameters, Prepare, Invariant, TypeOK, CompletionSafety, AtMostOnce, IdentitySafety, RecoverySafety, PreparedSafety, ObjectSafety, CountSafety, Eligible, Receipt, Phases

THEOREM TestSuccessPreserves == Parameters /\ Invariant /\ TestSuccess => Invariant'
BY SMT DEF Parameters, TestSuccess, Invariant, TypeOK, CompletionSafety, AtMostOnce, IdentitySafety, RecoverySafety, PreparedSafety, ObjectSafety, CountSafety, Eligible, Receipt, Phases

THEOREM TestFailurePreserves == Parameters /\ Invariant /\ TestFailure => Invariant'
BY SMT DEF Parameters, TestFailure, Invariant, TypeOK, CompletionSafety, AtMostOnce, IdentitySafety, RecoverySafety, PreparedSafety, ObjectSafety, CountSafety, Eligible, Receipt, Phases

THEOREM ExternalEditPreserves == Parameters /\ Invariant /\ ExternalEdit => Invariant'
BY SMT DEF Parameters, ExternalEdit, Invariant, TypeOK, CompletionSafety, AtMostOnce, IdentitySafety, RecoverySafety, PreparedSafety, ObjectSafety, CountSafety, Eligible, Receipt, Phases

THEOREM ExternalIndexPreserves == Parameters /\ Invariant /\ ExternalIndex => Invariant'
BY SMT DEF Parameters, ExternalIndex, Invariant, TypeOK, CompletionSafety, AtMostOnce, IdentitySafety, RecoverySafety, PreparedSafety, ObjectSafety, CountSafety, Eligible, Receipt, Phases

THEOREM ExternalHeadPreserves == Parameters /\ Invariant /\ ExternalHead => Invariant'
BY SMT DEF Parameters, ExternalHead, Invariant, TypeOK, CompletionSafety, AtMostOnce, IdentitySafety, RecoverySafety, PreparedSafety, ObjectSafety, CountSafety, Eligible, Receipt, Phases

THEOREM JournalPreparePreserves == Parameters /\ Invariant /\ JournalPrepare => Invariant'
BY SMT DEF Parameters, JournalPrepare, Invariant, TypeOK, CompletionSafety, AtMostOnce, IdentitySafety, RecoverySafety, PreparedSafety, ObjectSafety, CountSafety, Eligible, Receipt, Phases

THEOREM CreateCommitPreserves == Parameters /\ Invariant /\ CreateCommit => Invariant'
BY SMT DEF Parameters, CreateCommit, Invariant, TypeOK, CompletionSafety, AtMostOnce, IdentitySafety, RecoverySafety, PreparedSafety, ObjectSafety, CountSafety, Eligible, Receipt, Phases

THEOREM ReferencePreserves == Parameters /\ Invariant /\ Reference => Invariant'
BY SMT DEF Parameters, Reference, Invariant, TypeOK, CompletionSafety, AtMostOnce, IdentitySafety, RecoverySafety, PreparedSafety, ObjectSafety, CountSafety, Eligible, Receipt, Phases

THEOREM RecordReferencePreserves == Parameters /\ Invariant /\ RecordReference => Invariant'
BY SMT DEF Parameters, RecordReference, Invariant, TypeOK, CompletionSafety, AtMostOnce, IdentitySafety, RecoverySafety, PreparedSafety, ObjectSafety, CountSafety, Eligible, Receipt, Phases

THEOREM FinalizePreserves == Parameters /\ Invariant /\ Finalize => Invariant'
BY SMT DEF Parameters, Finalize, Invariant, TypeOK, CompletionSafety, AtMostOnce, IdentitySafety, RecoverySafety, PreparedSafety, ObjectSafety, CountSafety, Eligible, Receipt, Phases

THEOREM FinishPreserves == Parameters /\ Invariant /\ Finish => Invariant'
BY SMT DEF Parameters, Finish, Invariant, TypeOK, CompletionSafety, AtMostOnce, IdentitySafety, RecoverySafety, PreparedSafety, ObjectSafety, CountSafety, Eligible, Receipt, Phases

THEOREM CrashPreserves == Parameters /\ Invariant /\ Crash => Invariant'
BY SMT DEF Parameters, Crash, Invariant, TypeOK, CompletionSafety, AtMostOnce, IdentitySafety, RecoverySafety, PreparedSafety, ObjectSafety, CountSafety, Eligible, Receipt, Phases

THEOREM RetryPreserves == Parameters /\ Invariant /\ Retry => Invariant'
BY SMT DEF Parameters, Retry, Invariant, TypeOK, CompletionSafety, AtMostOnce, IdentitySafety, RecoverySafety, PreparedSafety, ObjectSafety, CountSafety, Eligible, Receipt, Phases

THEOREM RecoverPreserves == Parameters /\ Invariant /\ Recover => Invariant'
BY SMT DEF Parameters, Recover, Invariant, TypeOK, CompletionSafety, AtMostOnce, IdentitySafety, RecoverySafety, PreparedSafety, ObjectSafety, CountSafety, Eligible, Receipt, Phases

THEOREM AbortChangedPreserves == Parameters /\ Invariant /\ AbortChanged => Invariant'
BY SMT DEF Parameters, AbortChanged, Invariant, TypeOK, CompletionSafety, AtMostOnce, IdentitySafety, RecoverySafety, PreparedSafety, ObjectSafety, CountSafety, Eligible, Receipt, Phases

THEOREM NextPreserves == Parameters /\ Invariant /\ Next => Invariant'
BY PreparePreserves, TestSuccessPreserves, TestFailurePreserves, ExternalEditPreserves, ExternalIndexPreserves, ExternalHeadPreserves, JournalPreparePreserves, CreateCommitPreserves, ReferencePreserves, RecordReferencePreserves, FinalizePreserves, FinishPreserves, CrashPreserves, RetryPreserves, RecoverPreserves, AbortChangedPreserves
   DEF Next, LostIdentity, DoubleAdvance, PrematureCompletion, Parameters

THEOREM StutteringPreserves == Invariant /\ UNCHANGED vars => Invariant'
BY DEF vars, Invariant, TypeOK, CompletionSafety, AtMostOnce, IdentitySafety, RecoverySafety, PreparedSafety, ObjectSafety, CountSafety, Eligible, Receipt, Phases

THEOREM InductiveSafety == ASSUME Parameters PROVE Spec => []Invariant
<1>1. Init => Invariant
  BY Initialization
<1>2. Invariant /\ [Next]_vars => Invariant'
  BY NextPreserves, StutteringPreserves
<1>3. QED
  BY <1>1, <1>2, PTL DEF Spec

THEOREM CompletionF3 == Invariant => CompletionSafety
BY DEF Invariant
THEOREM AtMostOnceF4 == Invariant => AtMostOnce
BY DEF Invariant
THEOREM RecoveryF5 == Invariant => RecoverySafety /\ IdentitySafety
BY DEF Invariant
THEOREM RecoveryPreservesExternal == Recover => UNCHANGED <<work, index, head>>
BY DEF Recover
=============================================================================
