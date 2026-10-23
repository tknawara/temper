--------------------------- MODULE Submission ---------------------------
EXTENDS Naturals, FiniteSets, TLC
CONSTANTS Actors, Stages, Generations, Tests, Pack, MaxSubmissions, Fault
VARIABLES owner, phase, alive, serial, selected, candidate, capturedIndex,
          capturedHead, capturedPack, observed, passed, work, index, head,
          objects, referenced, completed, advances, current
vars == <<owner, phase, alive, serial, selected, candidate, capturedIndex,
          capturedHead, capturedPack, observed, passed, work, index, head,
          objects, referenced, completed, advances, current>>

Parameters == /\ Actors # {} /\ Stages \in Nat \ {0}
              /\ Generations \in Nat \ {0} /\ Tests # {}
              /\ MaxSubmissions \in Nat \ {0} /\ Fault = "none"
Phases == {"idle", "captured", "tested", "prepared", "commit-created", "ref-updated", "state-finalized"}
Receipt == [id |-> serial, stage |-> selected, candidate |-> candidate,
            pack |-> capturedPack, passed |-> passed, parent |-> capturedHead]
Eligible(r) == /\ r.passed /\ r.pack = Pack /\ r.stage < Stages
CompletionSafety == \A s \in completed : \E r \in referenced : r.stage = s /\ Eligible(r)
AtMostOnce == \A s \in 0..(Stages - 1) : advances[s] <= 1
CountSafety == \A s \in 0..(Stages - 1) : advances[s] = IF s \in completed THEN 1 ELSE 0
IdentitySafety == \A r \in referenced : Eligible(r)
RecoverySafety == referenced \subseteq objects
TypeOK == /\ owner \in Actors \cup {"none"} /\ phase \in Phases
          /\ alive \in BOOLEAN /\ serial \in 0..MaxSubmissions
          /\ selected \in 0..Stages /\ current \in 0..Stages
          /\ candidate \in 0..Generations /\ work \in 0..Generations
          /\ capturedIndex \in 0..Generations /\ index \in 0..Generations
          /\ capturedHead \in 0..(Generations + MaxSubmissions)
          /\ head \in 0..(Generations + MaxSubmissions)
          /\ observed \subseteq Tests /\ passed \in BOOLEAN
          /\ capturedPack = Pack
          /\ completed \subseteq 0..(Stages - 1)
          /\ advances \in [0..(Stages - 1) -> Nat]
PreparedSafety == /\ (passed => observed = Tests /\ capturedPack = Pack)
                  /\ (phase \in {"commit-created", "ref-updated", "state-finalized"} =>
                         Receipt \in objects)
                  /\ (phase \in {"ref-updated", "state-finalized"} =>
                         Receipt \in referenced)
                  /\ (phase # "idle" => selected < Stages)
ObjectSafety == \A r \in objects : Eligible(r)
Invariant == TypeOK /\ CompletionSafety /\ AtMostOnce /\ IdentitySafety
             /\ RecoverySafety /\ PreparedSafety /\ ObjectSafety /\ CountSafety

Init == /\ owner = "none" /\ phase = "idle" /\ alive = TRUE /\ serial = 0
        /\ selected = 0 /\ candidate = 0 /\ capturedIndex = 0 /\ capturedHead = 0
        /\ capturedPack = Pack /\ observed = {} /\ passed = FALSE
        /\ work = 0 /\ index = 0 /\ head = 0 /\ objects = {} /\ referenced = {}
        /\ completed = {} /\ advances = [s \in 0..(Stages - 1) |-> 0] /\ current = 0

Prepare(a) == /\ alive /\ owner = "none" /\ phase = "idle"
              /\ current < Stages /\ serial < MaxSubmissions
              /\ owner' = a /\ phase' = "captured" /\ serial' = serial + 1
              /\ selected' = current /\ candidate' = work /\ capturedIndex' = index
              /\ capturedHead' = head /\ capturedPack' = Pack
              /\ observed' = {} /\ passed' = FALSE
              /\ UNCHANGED <<alive, work, index, head, objects, referenced, completed, advances, current>>
TestSuccess == /\ alive /\ phase = "captured" /\ phase' = "tested"
               /\ observed' = Tests /\ passed' = TRUE
               /\ UNCHANGED <<owner, alive, serial, selected, candidate, capturedIndex,
                    capturedHead, capturedPack, work, index, head, objects, referenced, completed, advances, current>>
TestFailure == /\ alive /\ phase = "captured" /\ phase' = "idle"
               /\ owner' = "none" /\ passed' = FALSE /\ observed' = {}
               /\ UNCHANGED <<alive, serial, selected, candidate, capturedIndex,
                    capturedHead, capturedPack, work, index, head, objects, referenced, completed, advances, current>>
ExternalEdit == /\ work < Generations /\ work' = work + 1
                /\ UNCHANGED <<owner, phase, alive, serial, selected, candidate, capturedIndex,
                     capturedHead, capturedPack, observed, passed, index, head, objects, referenced, completed, advances, current>>
ExternalIndex == /\ index < Generations /\ index' = index + 1
                 /\ UNCHANGED <<owner, phase, alive, serial, selected, candidate, capturedIndex,
                      capturedHead, capturedPack, observed, passed, work, head, objects, referenced, completed, advances, current>>
ExternalHead == /\ head < Generations + MaxSubmissions /\ head' = head + 1
                /\ UNCHANGED <<owner, phase, alive, serial, selected, candidate, capturedIndex,
                     capturedHead, capturedPack, observed, passed, work, index, objects, referenced, completed, advances, current>>
JournalPrepare == /\ alive /\ phase = "tested" /\ passed /\ observed = Tests
                  /\ work = candidate /\ index = capturedIndex /\ head = capturedHead
                  /\ phase' = "prepared"
                  /\ UNCHANGED <<owner, alive, serial, selected, candidate, capturedIndex,
                       capturedHead, capturedPack, observed, passed, work, index, head, objects, referenced, completed, advances, current>>
CreateCommit == /\ alive /\ phase = "prepared" /\ passed /\ observed = Tests
                /\ work = candidate /\ index = capturedIndex /\ head = capturedHead
                /\ objects' = objects \cup {Receipt} /\ phase' = "commit-created"
                /\ UNCHANGED <<owner, alive, serial, selected, candidate, capturedIndex,
                     capturedHead, capturedPack, observed, passed, work, index, head, referenced, completed, advances, current>>
Reference == /\ alive /\ phase = "commit-created" /\ head = capturedHead
             /\ head < Generations + MaxSubmissions /\ head' = head + 1
             /\ referenced' = referenced \cup {Receipt}
             /\ UNCHANGED <<owner, phase, alive, serial, selected, candidate, capturedIndex,
                  capturedHead, capturedPack, observed, passed, work, index, objects, completed, advances, current>>
RecordReference == /\ alive /\ phase = "commit-created" /\ Receipt \in referenced
                   /\ phase' = "ref-updated"
                   /\ UNCHANGED <<owner, alive, serial, selected, candidate, capturedIndex,
                        capturedHead, capturedPack, observed, passed, work, index, head, objects, referenced, completed, advances, current>>
Finalize == /\ alive /\ phase = "ref-updated" /\ Receipt \in referenced
            /\ selected = current /\ selected \notin completed
            /\ completed' = completed \cup {selected}
            /\ advances' = [advances EXCEPT ![selected] = @ + 1]
            /\ current' = current + 1 /\ phase' = "state-finalized"
            /\ UNCHANGED <<owner, alive, serial, selected, candidate, capturedIndex,
                 capturedHead, capturedPack, observed, passed, work, index, head, objects, referenced>>
Finish == /\ alive /\ phase = "state-finalized" /\ phase' = "idle" /\ owner' = "none"
          /\ UNCHANGED <<alive, serial, selected, candidate, capturedIndex, capturedHead,
               capturedPack, observed, passed, work, index, head, objects, referenced, completed, advances, current>>
Crash == /\ alive /\ alive' = FALSE /\ owner' = "none"
         /\ UNCHANGED <<phase, serial, selected, candidate, capturedIndex, capturedHead,
              capturedPack, observed, passed, work, index, head, objects, referenced, completed, advances, current>>
Retry == /\ ~alive /\ alive' = TRUE
         /\ UNCHANGED <<owner, phase, serial, selected, candidate, capturedIndex, capturedHead,
              capturedPack, observed, passed, work, index, head, objects, referenced, completed, advances, current>>
Recover == /\ alive /\ owner = "none" /\ phase # "idle"
           /\ phase' = IF Receipt \in referenced /\ selected \notin completed THEN "ref-updated"
                         ELSE "idle"
           /\ UNCHANGED <<owner, alive, serial, selected, candidate, capturedIndex, capturedHead,
                capturedPack, observed, passed, work, index, head, objects, referenced, completed, advances, current>>
AbortChanged == /\ alive /\ phase \in {"tested", "prepared", "commit-created"}
                /\ Receipt \notin referenced
                /\ (work # candidate \/ index # capturedIndex \/ head # capturedHead)
                /\ phase' = "idle" /\ owner' = "none"
                /\ UNCHANGED <<alive, serial, selected, candidate, capturedIndex, capturedHead,
                     capturedPack, observed, passed, work, index, head, objects, referenced, completed, advances, current>>

\* Deliberate semantic bugs, enabled only by separately named negative configurations.
LostIdentity == /\ Fault = "identity" /\ phase = "commit-created"
                /\ referenced' = referenced \cup {[Receipt EXCEPT !.pack = "foreign"]}
                /\ UNCHANGED <<owner, phase, alive, serial, selected, candidate, capturedIndex,
                     capturedHead, capturedPack, observed, passed, work, index, head, objects, completed, advances, current>>
DoubleAdvance == /\ Fault = "double" /\ phase = "state-finalized"
                 /\ advances' = [advances EXCEPT ![selected] = @ + 1]
                 /\ UNCHANGED <<owner, phase, alive, serial, selected, candidate, capturedIndex,
                      capturedHead, capturedPack, observed, passed, work, index, head, objects, referenced, completed, current>>
PrematureCompletion == /\ Fault = "premature" /\ phase = "prepared"
                       /\ completed' = completed \cup {selected}
                       /\ UNCHANGED <<owner, phase, alive, serial, selected, candidate, capturedIndex,
                            capturedHead, capturedPack, observed, passed, work, index, head, objects, referenced, advances, current>>
Next == (\E a \in Actors : Prepare(a)) \/ TestSuccess \/ TestFailure \/ ExternalEdit
        \/ ExternalIndex \/ ExternalHead \/ JournalPrepare \/ CreateCommit \/ Reference \/ RecordReference \/ Finalize
        \/ Finish \/ Crash \/ Retry \/ Recover \/ AbortChanged
        \/ LostIdentity \/ DoubleAdvance \/ PrematureCompletion
Spec == Init /\ [][Next]_vars
\* Recovery witness omits RecordReference: only crash/retry/recovery can finalize.
RecoveryNext == (\E a \in Actors : Prepare(a)) \/ TestSuccess \/ TestFailure
                \/ JournalPrepare \/ CreateCommit \/ Reference \/ Finalize
                \/ Finish \/ Crash \/ Retry \/ Recover \/ AbortChanged
RecoverySpec == Init /\ [][RecoveryNext]_vars
NoCompletion == completed = {}
=============================================================================
