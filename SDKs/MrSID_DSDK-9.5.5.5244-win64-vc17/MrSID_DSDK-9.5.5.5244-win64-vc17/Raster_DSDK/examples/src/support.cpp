// 
// This code is property of Celartem, Inc dba Extensis.
// Copyright (c) 1995-2023. All rights reserved.
// Use permitted only under license from Extensis.
// 
/* PUBLIC */

#include "support.h"
#include "lt_utilStatusStrings.h"

#ifndef _WIN32
#include <unistd.h>
#endif


LT_STATUS DisplayError(LT_STATUS sts,
                       const char *expression, 
                       const char *filename, int line)
{
   // strip the path in the filename
   const char *basename = strrchr(filename, '/');
   if(basename == nullptr)
   {
      basename = strrchr(filename, '\\');
      if(basename == nullptr)
         basename = filename;
   }

#ifdef __ANDROID__
   LOGE("*** test failed: %s:%d: %s\n", basename, line, expression);
#else
   fprintf(stderr, "*** test failed: %s:%d: %s\n", basename, line, expression);
#endif

   const char *message = getLastStatusString(sts);
   if(message != nullptr)
   {
#ifdef __ANDROID__
	   LOGE("      error message: %s\n", message);
#else
	   fprintf(stderr, "      error message: %s\n", message);
#endif
   }

   return sts;
}

void
Remove(const char* file)
{
   unlink(file);
}

static long
readFile(const char* file, char*& buf)
{
   FILE* fp = fopen(file,"rb");
   if (!fp)
   {
      printf("*** file does not exist: %s\n", file);
      exit(1);
   }
   fseek(fp,0,SEEK_END);
   long len = ftell(fp);
   fseek(fp,0,SEEK_SET);
   buf = new char[len];
   int cnt = (int)fread(buf, 1, len, fp);
   TEST_BOOL(cnt==len);
   fclose(fp);
   return len;
}


int
Compare(const char* file1,
        const char* file2)
{
   return (GetNumDiffs(file1, file2) == 0);
}


int
GetNumDiffs(const char *file1,
            const char *file2)
{
   char* buf1 = nullptr;
   long len1 = readFile(file1, buf1);
   char* buf2 = nullptr;
   long len2 = readFile(file2, buf2);
   int diffs = 0;
   for (int i = 0; i < len1 && i < len2; i++)
      if (buf1[i] != buf2[i])
         diffs++;
   if (len1 > len2)
      diffs += (len1 - len2);
   else if (len2 > len1)
      diffs += (len2 - len1);
   delete[] buf1;
   delete[] buf2;
   return diffs;
}


void
checkCwd()
{
   FILE* fp = fopen("README-examples.txt","rb");
   if (!fp)
   {
      printf("*** example must be run from ./examples directory\n");
      exit(1);
   }
   fclose(fp);
}
