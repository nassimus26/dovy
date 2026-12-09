// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.intellij

import com.intellij.extapi.psi.PsiFileBase
import com.intellij.lang.ASTNode
import com.intellij.lang.Commenter
import com.intellij.lang.ParserDefinition
import com.intellij.lang.PsiParser
import com.intellij.lexer.Lexer
import com.intellij.openapi.fileTypes.FileType
import com.intellij.openapi.project.Project
import com.intellij.psi.FileViewProvider
import com.intellij.psi.PsiElement
import com.intellij.psi.PsiFile
import com.intellij.psi.tree.IFileElementType
import com.intellij.psi.tree.TokenSet
import com.intellij.extapi.psi.ASTWrapperPsiElement

class DovyFile(viewProvider: FileViewProvider) : PsiFileBase(viewProvider, DovyLanguage) {
    override fun getFileType(): FileType = DovyFileType
    override fun toString(): String = "Dovy file"
}

/**
 * The PSI tree is flat: the file and its tokens. Everything that needs the
 * structure of the program (references, types, refactorings) comes from
 * `dovy lsp`, so the IDE never holds a second parser that could disagree.
 */
class DovyParserDefinition : ParserDefinition {
    override fun createLexer(project: Project?): Lexer = DovyLexer()

    override fun createParser(project: Project?): PsiParser = PsiParser { root, builder ->
        val file = builder.mark()
        while (!builder.eof()) builder.advanceLexer()
        file.done(root)
        builder.treeBuilt
    }

    override fun getFileNodeType(): IFileElementType = FILE
    override fun getCommentTokens(): TokenSet = DovyTokens.COMMENTS
    override fun getStringLiteralElements(): TokenSet = DovyTokens.STRINGS
    override fun getWhitespaceTokens(): TokenSet = DovyTokens.WHITESPACE
    override fun createElement(node: ASTNode): PsiElement = ASTWrapperPsiElement(node)
    override fun createFile(viewProvider: FileViewProvider): PsiFile = DovyFile(viewProvider)

    companion object {
        val FILE = IFileElementType(DovyLanguage)
    }
}

class DovyCommenter : Commenter {
    override fun getLineCommentPrefix(): String = "//"
    override fun getBlockCommentPrefix(): String = "/*"
    override fun getBlockCommentSuffix(): String = "*/"
    override fun getCommentedBlockCommentPrefix(): String? = null
    override fun getCommentedBlockCommentSuffix(): String? = null
}
