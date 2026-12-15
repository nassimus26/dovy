<?php
declare(strict_types=1);

function topicUrl(int $id,string $title,int $page=1): string {
    $slug=preg_replace('/[^\p{L}\p{N}]+/u','-',strtolower($title));
    preg_match('/^.{0,80}/u',$slug,$match);
    $slug=rawurlencode(trim($match[0],'-') ?: 'discussion');
    return "/community/$id-$slug/".($page>1?"?page=$page":'');
}
