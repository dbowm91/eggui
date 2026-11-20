//! Questions M001: the structured question an agent asks the owner.
//!
//! A run that calls `ask_question` parks here until the owner answers. The
//! registry is process-local by design: the run that waits and the code that
//! holds the answer are the same process, and a restart already reaps a
//! running run as interrupted. Nothing here is durable and nothing here is a
//! message. The answers travel back to the model as the tool result, so the
//! transcript stays a conversation between the owner and the agent.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use eggui_core::{PendingQuestion, QuestionOption};
use tokio::sync::oneshot;

/// How many questions one call may ask. A longer list is not a better
/// conversation, it is a form.
pub const MAX_QUESTIONS: usize = 5;
/// How many options one question may offer.
pub const MAX_OPTIONS: usize = 8;
/// The longest a question prompt may be.
pub const MAX_PROMPT_CHARS: usize = 500;
/// The longest an option label may be.
pub const MAX_OPTION_CHARS: usize = 200;
/// The longest an owner's own answer may be.
pub const MAX_ANSWER_CHARS: usize = 2_000;

/// One set of questions a run is waiting on.
#[derive(Debug, Clone)]
pub struct QuestionSet {
    pub id: String,
    pub run_id: String,
    pub conversation_id: String,
    pub questions: Vec<PendingQuestion>,
    pub created_at_ms: i64,
}

/// The owner's answer to one question.
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct QuestionAnswer {
    pub question_id: String,
    /// The option the owner picked, when they picked one.
    #[serde(default)]
    pub option_id: Option<String>,
    /// The owner's own answer, when they typed one.
    #[serde(default)]
    pub text: Option<String>,
    /// True when the owner skipped the question.
    #[serde(default)]
    pub skipped: bool,
}

/// The registry of pending question sets.
#[derive(Clone, Default)]
pub struct QuestionRegistry {
    inner: Arc<Mutex<HashMap<String, Pending>>>,
}

#[derive(Debug)]
struct Pending {
    set: QuestionSet,
    /// The waiter. It is taken when the owner answers, when the run is
    /// cancelled, or when the registry is dropped.
    answer: Option<oneshot::Sender<Vec<QuestionAnswer>>>,
}

impl QuestionRegistry {
    /// Register a question set and hand back the receiver the run waits on.
    pub fn register(&self, set: QuestionSet) -> oneshot::Receiver<Vec<QuestionAnswer>> {
        let (sender, receiver) = oneshot::channel();
        let id = set.id.clone();
        if let Ok(mut pending) = self.inner.lock() {
            pending.insert(
                id,
                Pending {
                    set,
                    answer: Some(sender),
                },
            );
        }
        receiver
    }

    /// The pending set, for a client that reconnects and asks again.
    pub fn get(&self, id: &str) -> Option<QuestionSet> {
        self.inner
            .lock()
            .ok()
            .and_then(|pending| pending.get(id).map(|entry| entry.set.clone()))
    }

    /// Every pending set for one conversation, oldest first.
    pub fn for_conversation(&self, conversation_id: &str) -> Vec<QuestionSet> {
        let Ok(pending) = self.inner.lock() else {
            return Vec::new();
        };
        let mut sets: Vec<QuestionSet> = pending
            .values()
            .filter(|entry| entry.set.conversation_id == conversation_id)
            .map(|entry| entry.set.clone())
            .collect();
        sets.sort_by_key(|set| set.created_at_ms);
        sets
    }

    /// Deliver the owner's answers. Returns false when the id is unknown or
    /// the set was already answered.
    pub fn answer(&self, id: &str, answers: Vec<QuestionAnswer>) -> bool {
        let Ok(mut pending) = self.inner.lock() else {
            return false;
        };
        let Some(entry) = pending.get_mut(id) else {
            return false;
        };
        let Some(sender) = entry.answer.take() else {
            return false;
        };
        pending.remove(id);
        // A closed receiver means the run gave up first. The answer is then
        // dropped rather than resurrected.
        sender.send(answers).is_ok()
    }

    /// Drop every pending set for one run. The waiting run sees a closed
    /// channel and treats the question as unanswered.
    pub fn cancel_run(&self, run_id: &str) {
        let Ok(mut pending) = self.inner.lock() else {
            return;
        };
        pending.retain(|_, entry| entry.set.run_id != run_id);
    }

    /// Drop the set for one question id, if it is still pending.
    pub fn cancel(&self, id: &str) {
        if let Ok(mut pending) = self.inner.lock() {
            pending.remove(id);
        }
    }
}

/// The questions a model asked, after validation.
///
/// The model does not choose the ids: the server assigns them, so an answer
/// can never name a question that was not asked, and the option ids stay
/// stable for the life of the set.
pub fn build_questions(questions: &[PendingQuestion]) -> Result<Vec<PendingQuestion>, String> {
    if questions.is_empty() {
        return Err("ask at least one question".into());
    }
    if questions.len() > MAX_QUESTIONS {
        return Err(format!("ask at most {MAX_QUESTIONS} questions in one call"));
    }
    let mut built = Vec::with_capacity(questions.len());
    for (index, question) in questions.iter().enumerate() {
        let prompt = question.prompt.trim();
        if prompt.is_empty() {
            return Err(format!("question {} has no text", index + 1));
        }
        if prompt.chars().count() > MAX_PROMPT_CHARS {
            return Err(format!(
                "question {} is longer than {MAX_PROMPT_CHARS} characters",
                index + 1
            ));
        }
        if question.options.len() > MAX_OPTIONS {
            return Err(format!(
                "question {} offers more than {MAX_OPTIONS} options",
                index + 1
            ));
        }
        let mut options = Vec::with_capacity(question.options.len());
        for (option_index, option) in question.options.iter().enumerate() {
            let label = option.label.trim();
            if label.is_empty() {
                return Err(format!(
                    "question {} option {} has no label",
                    index + 1,
                    option_index + 1
                ));
            }
            if label.chars().count() > MAX_OPTION_CHARS {
                return Err(format!(
                    "question {} option {} is longer than {MAX_OPTION_CHARS} characters",
                    index + 1,
                    option_index + 1
                ));
            }
            options.push(QuestionOption {
                id: format!("q{}o{}", index + 1, option_index + 1),
                label: label.to_owned(),
            });
        }
        built.push(PendingQuestion {
            id: format!("q{}", index + 1),
            prompt: prompt.to_owned(),
            options,
            // The owner is never boxed into the agent's list: every question
            // takes a typed answer, with or without options.
            allow_freeform: true,
            // Skipping is always allowed. A question the owner cannot skip is
            // a question that can block a run forever.
            allow_skip: true,
        });
    }
    Ok(built)
}

/// Validate the owner's answers against the questions that were asked.
///
/// Every question gets an answer: a question the owner did not touch is a
/// skipped question, not a missing one.
pub fn validate_answers(
    questions: &[PendingQuestion],
    answers: &[QuestionAnswer],
) -> Result<Vec<QuestionAnswer>, String> {
    let mut settled = Vec::with_capacity(questions.len());
    for question in questions {
        let answer = answers
            .iter()
            .find(|candidate| candidate.question_id == question.id);
        let Some(answer) = answer else {
            settled.push(QuestionAnswer {
                question_id: question.id.clone(),
                option_id: None,
                text: None,
                skipped: true,
            });
            continue;
        };
        if let Some(option_id) = answer.option_id.as_ref() {
            if !question
                .options
                .iter()
                .any(|option| &option.id == option_id)
            {
                return Err(format!(
                    "option {option_id} is not one of the options of question {}",
                    question.id
                ));
            }
        }
        let text = answer
            .text
            .as_ref()
            .map(|value| value.trim())
            .filter(|value| !value.is_empty());
        if let Some(text) = text {
            if text.chars().count() > MAX_ANSWER_CHARS {
                return Err(format!(
                    "the answer to question {} is longer than {MAX_ANSWER_CHARS} characters",
                    question.id
                ));
            }
        }
        let skipped = answer.skipped || (answer.option_id.is_none() && text.is_none());
        settled.push(QuestionAnswer {
            question_id: question.id.clone(),
            option_id: answer.option_id.clone(),
            text: text.map(str::to_owned),
            skipped,
        });
    }
    Ok(settled)
}

/// The tool result the model reads once the owner has answered.
///
/// It is plain JSON so the model sees exactly what the owner chose, what the
/// owner typed, and which questions were skipped. A skipped question is
/// reported as skipped: the model must decide what to do without it rather
/// than invent an answer.
pub fn answer_payload(questions: &[PendingQuestion], answers: &[QuestionAnswer]) -> String {
    let mut payload = serde_json::Map::new();
    payload.insert("answered".into(), serde_json::Value::Bool(true));
    let entries: Vec<serde_json::Value> = questions
        .iter()
        .map(|question| {
            let answer = answers
                .iter()
                .find(|candidate| candidate.question_id == question.id);
            let option_label = answer
                .and_then(|answer| answer.option_id.as_ref())
                .and_then(|option_id| {
                    question
                        .options
                        .iter()
                        .find(|option| &option.id == option_id)
                })
                .map(|option| option.label.clone());
            let mut entry = serde_json::Map::new();
            entry.insert(
                "question".into(),
                serde_json::Value::String(question.prompt.clone()),
            );
            if let Some(label) = option_label {
                entry.insert("selected".into(), serde_json::Value::String(label));
            }
            if let Some(text) = answer.and_then(|answer| answer.text.clone()) {
                entry.insert("answer".into(), serde_json::Value::String(text));
            }
            if answer.map(|answer| answer.skipped).unwrap_or(true) {
                entry.insert("skipped".into(), serde_json::Value::Bool(true));
            }
            serde_json::Value::Object(entry)
        })
        .collect();
    payload.insert("answers".into(), serde_json::Value::Array(entries));
    serde_json::Value::Object(payload).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(prompt: &str, options: &[&str]) -> PendingQuestion {
        PendingQuestion {
            id: String::new(),
            prompt: prompt.to_owned(),
            options: options
                .iter()
                .map(|label| QuestionOption {
                    id: String::new(),
                    label: (*label).to_owned(),
                })
                .collect(),
            allow_freeform: false,
            allow_skip: true,
        }
    }

    #[test]
    fn the_server_owns_the_question_and_option_ids() {
        let built = build_questions(&[asked("Which runtime?", &["VM", "Local"])]).unwrap();
        assert_eq!(built[0].id, "q1");
        assert_eq!(built[0].options[0].id, "q1o1");
        assert_eq!(built[0].options[1].id, "q1o2");
        // A question with options always accepts a typed answer, and every
        // question can be skipped: a question that blocks a run forever is a
        // bug, not a policy.
        assert!(built[0].allow_freeform);
        assert!(built[0].allow_skip);
    }

    #[test]
    fn a_free_form_question_accepts_a_typed_answer() {
        let built = build_questions(&[asked("Anything else?", &[])]).unwrap();
        assert!(built[0].allow_freeform);
        assert!(built[0].options.is_empty());
    }

    #[test]
    fn an_empty_or_oversized_question_list_is_refused() {
        assert!(build_questions(&[]).is_err());
        let many: Vec<PendingQuestion> = (0..MAX_QUESTIONS + 1)
            .map(|index| asked(&format!("Q{index}"), &[]))
            .collect();
        assert!(build_questions(&many).is_err());
    }

    #[test]
    fn a_blank_question_is_refused() {
        assert!(build_questions(&[asked("   ", &[])]).is_err());
    }

    #[test]
    fn an_unanswered_question_counts_as_skipped() {
        let built = build_questions(&[asked("Which runtime?", &["VM"])]).unwrap();
        let answers = validate_answers(&built, &[]).unwrap();
        assert!(answers[0].skipped);
        assert!(answers[0].option_id.is_none());
    }

    #[test]
    fn an_option_of_another_question_is_refused() {
        let built = build_questions(&[asked("First?", &["A"]), asked("Second?", &["B"])]).unwrap();
        let answers = vec![QuestionAnswer {
            question_id: "q1".into(),
            option_id: Some("q2o1".into()),
            text: None,
            skipped: false,
        }];
        assert!(validate_answers(&built, &answers).is_err());
    }

    #[test]
    fn the_payload_reports_the_choice_the_answer_and_the_skips() {
        let built = build_questions(&[
            asked("Which runtime?", &["VM", "Local"]),
            asked("Anything?", &[]),
        ])
        .unwrap();
        let answers = vec![QuestionAnswer {
            question_id: "q1".into(),
            option_id: Some("q1o1".into()),
            text: None,
            skipped: false,
        }];
        let answers = validate_answers(&built, &answers).unwrap();
        let payload = answer_payload(&built, &answers);
        assert!(payload.contains("\"selected\":\"VM\""), "{payload}");
        assert!(payload.contains("\"skipped\":true"), "{payload}");
    }

    #[tokio::test]
    async fn an_answer_wakes_the_waiting_run() {
        let registry = QuestionRegistry::default();
        let set = QuestionSet {
            id: "q-set-1".into(),
            run_id: "run-1".into(),
            conversation_id: "conv-1".into(),
            questions: build_questions(&[asked("Which runtime?", &["VM"])]).unwrap(),
            created_at_ms: 1,
        };
        let receiver = registry.register(set);
        assert_eq!(registry.for_conversation("conv-1").len(), 1);
        let asked = build_questions(&[asked("Which runtime?", &["VM"])]).unwrap();
        let answers = validate_answers(&asked, &[]).unwrap();
        assert!(registry.answer("q-set-1", answers));
        let answers = receiver.await.unwrap();
        assert_eq!(answers.len(), 1);
        assert!(answers[0].skipped);
        // The set is gone once it is answered.
        assert!(registry.get("q-set-1").is_none());
    }

    #[tokio::test]
    async fn a_cancelled_run_releases_its_question() {
        let registry = QuestionRegistry::default();
        let set = QuestionSet {
            id: "q-set-2".into(),
            run_id: "run-2".into(),
            conversation_id: "conv-2".into(),
            questions: build_questions(&[asked("Which runtime?", &["VM"])]).unwrap(),
            created_at_ms: 1,
        };
        let receiver = registry.register(set);
        registry.cancel_run("run-2");
        assert!(receiver.await.is_err());
        assert!(registry.for_conversation("conv-2").is_empty());
    }
}
