ALTER TABLE conversations ADD COLUMN title_is_manual INTEGER NOT NULL DEFAULT 0 CHECK(title_is_manual IN (0,1));
CREATE TABLE folders (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL UNIQUE CHECK(length(name) BETWEEN 1 AND 80),
    created_at_ms INTEGER NOT NULL
);
CREATE TABLE conversation_folders (
    conversation_id TEXT NOT NULL REFERENCES conversations(id) ON DELETE CASCADE,
    folder_id TEXT NOT NULL REFERENCES folders(id) ON DELETE CASCADE,
    PRIMARY KEY(conversation_id)
);
CREATE TABLE conversation_drafts (
    conversation_id TEXT PRIMARY KEY REFERENCES conversations(id) ON DELETE CASCADE,
    content TEXT NOT NULL CHECK(length(content) <= 1048576),
    updated_at_ms INTEGER NOT NULL
);
CREATE VIRTUAL TABLE message_fts USING fts5(
    message_id UNINDEXED,
    conversation_id UNINDEXED,
    branch_id UNINDEXED,
    role UNINDEXED,
    title,
    content,
    tokenize='unicode61'
);
INSERT INTO message_fts(message_id,conversation_id,branch_id,role,title,content)
SELECT m.id,m.conversation_id,m.branch_id,m.role,CASE WHEN m.id=(SELECT first_message.id FROM messages first_message WHERE first_message.conversation_id=m.conversation_id ORDER BY first_message.created_at_ms,first_message.id LIMIT 1) THEN c.title ELSE '' END,
       coalesce((SELECT group_concat(json_extract(j.value,'$.text'),' ') FROM json_each(m.content_json) j),'')
FROM messages m JOIN conversations c ON c.id=m.conversation_id;
CREATE TRIGGER messages_fts_insert AFTER INSERT ON messages BEGIN
    INSERT INTO message_fts(message_id,conversation_id,branch_id,role,title,content)
    SELECT new.id,new.conversation_id,new.branch_id,new.role,CASE WHEN new.id=(SELECT first_message.id FROM messages first_message WHERE first_message.conversation_id=new.conversation_id ORDER BY first_message.created_at_ms,first_message.id LIMIT 1) THEN c.title ELSE '' END,
           coalesce((SELECT group_concat(json_extract(j.value,'$.text'),' ') FROM json_each(new.content_json) j),'')
    FROM conversations c WHERE c.id=new.conversation_id;
END;
CREATE TRIGGER messages_fts_delete AFTER DELETE ON messages BEGIN
    DELETE FROM message_fts WHERE message_id=old.id;
END;
CREATE TRIGGER conversations_fts_title AFTER UPDATE OF title ON conversations BEGIN
    UPDATE message_fts SET title=new.title WHERE conversation_id=new.id AND message_id=(SELECT id FROM messages WHERE conversation_id=new.id ORDER BY created_at_ms,id LIMIT 1);
END;
PRAGMA user_version=3;
