ALTER TABLE conversations ADD COLUMN model_ui INTEGER NOT NULL DEFAULT 1 CHECK(model_ui IN (0,1));

DROP TRIGGER messages_fts_insert;
CREATE TRIGGER messages_fts_insert AFTER INSERT ON messages BEGIN
    INSERT INTO message_fts(message_id,conversation_id,branch_id,role,title,content)
    SELECT new.id,new.conversation_id,new.branch_id,new.role,CASE WHEN new.id=(SELECT first_message.id FROM messages first_message WHERE first_message.conversation_id=new.conversation_id ORDER BY first_message.created_at_ms,first_message.id LIMIT 1) THEN c.title ELSE '' END,
           coalesce((SELECT group_concat(strip_widget_fences(json_extract(j.value,'$.text')),' ') FROM json_each(new.content_json) j),'')
    FROM conversations c WHERE c.id=new.conversation_id;
END;

DELETE FROM message_fts;
INSERT INTO message_fts(message_id,conversation_id,branch_id,role,title,content)
SELECT m.id,m.conversation_id,m.branch_id,m.role,CASE WHEN m.id=(SELECT first_message.id FROM messages first_message WHERE first_message.conversation_id=m.conversation_id ORDER BY first_message.created_at_ms,first_message.id LIMIT 1) THEN c.title ELSE '' END,
       coalesce((SELECT group_concat(strip_widget_fences(json_extract(j.value,'$.text')),' ') FROM json_each(m.content_json) j),'')
FROM messages m JOIN conversations c ON c.id=m.conversation_id;

PRAGMA user_version=12;
