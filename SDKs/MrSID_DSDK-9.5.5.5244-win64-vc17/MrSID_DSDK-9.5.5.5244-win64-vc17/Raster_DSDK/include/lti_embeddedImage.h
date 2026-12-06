// 
// This code is property of Celartem, Inc dba Extensis.
// Copyright (c) 1995-2023. All rights reserved.
// Use permitted only under license from Extensis.
// 

#ifndef LTI_EMBEDDED_IMAGE_H
#define LTI_EMBEDDED_IMAGE_H

// lt_lib_mrsid_core
#include "lti_imageFilter.h"
#include "lti_imageStageOverrides.h"
#include "lti_scene.h"
#include "lti_sceneBuffer.h"

LT_BEGIN_LIZARDTECH_NAMESPACE

/**
 * create a larger frame for the image
 *
 * Creates a new image stage of the given size, containing the input image
 * stage within it.
 *
 * This class is used to make an image stage "larger", e.g. to place an image
 * on a larger "canvas" for more flexible decoding.  This class is used
 * by the LTIMosaicFilter class to simplify certain computations by making
 * all the input images map to the same underlying grid shape and size.
 *
 * The embedding process honors the background and nodata pixel settings.
 *
 * The LTIGeoCoord information for the image stage is updated appropriately.
 */
#ifdef SWIG
class LTIEmbeddedImage : public LTIImageFilter
#else
class LTIEmbeddedImage : public LTIOverrideDimensions
                                <LTIOverridePixelProps
                                <LTIOverrideGeoCoord
                                <LTIImageFilter> > >
#endif
{
   LTI_REFERENCE_COUNTED_BOILERPLATE(LTIEmbeddedImage);
public:
   enum AlphaMode
   {
      DoNothing,
      FromMerge,
      FromSourceRectangle,
   };

   /**
    * initialize
    *
    * Creates an image stage whose input image is placed within a much larger
    * empty canvas.
    *
    * @param  srcImage         the base image
    * @param  newWidth         the width of the new image stage
    * @param  newHeight        the height of the new image stage
    * @param  newXPos          pixel x-position of the input image in the new image
    * @param  newYPos          pixel y-position of the input image in the new image
    * @param  backgroundPixel  background pixel color to use for the new image
    *                          (may be nullptr, in which case the input image's
    *                          background is used)
    * @param  nodataPixel      nodata pixel color to use for the new image
    *                          (may be nullptr, in which case the input image's
    *                          nodata is used)
    * @param alphaMode         how/should an alpha band be created?
    */
   LT_STATUS initialize(LTIImageStage *srcImage,
                        lt_uint32 newWidth,
                        lt_uint32 newHeight,
                        double newXPos,
                        double newYPos,
                        const LTIPixel *backgroundPixel,
                        const LTIPixel *nodataPixel,
                        AlphaMode alphaMode = DoNothing);

   LT_STATUS initialize(LTIImageStage *srcImage,
                        const LTIGeomRect<lt_int32> &cropRect,
                        const LTIPixel *backgroundPixel = nullptr,
                        const LTIPixel *nodataPixel = nullptr,
                        AlphaMode alphaMode = DoNothing);

   // LTIImage
   LT_STATUS getDimsAtMag(double mag,
                          lt_uint32 &width,
                          lt_uint32 &height) const;

   // LTIImageStage
   lt_int64 getEncodingCost(const LTIScene& scene) const;
   bool getReaderScene(const LTIScene &decodeScene,
                       LTIScene &readerScene) const;


   /**
    * control whether or not the background of the new "outer" image should be filled
    *
    * @param  fill         set to true to fill the background
    * @return success or failure
    */
   LT_STATUS setFillingBackground(bool fill);

   /**
    * query whether or not the background of the new "outer" image should be filled
    *
    * @return true if background to be filled
    */
   bool getFillingBackground(void) const;

   /**
    * Set the fill method which controls how noData pixels are matched.
    * @param method  fill method enum. See LTIPixelFillMethod
    * @param fuzzyThreshold  fill method enum. See LTIPixelFillMethod
    */
    LT_STATUS setFillMethod(LTIPixelFillMethod method,
                            double fuzzyThreshold /*= LTISceneBuffer::DefaultFuzzyThreshold*/);

   /**
    * Get the fill method.  See setFillMethod().
    */
   LTIPixelFillMethod getFillMethod(void) const;
   double getFuzzyThreshold(void) const;

   LT_STATUS setTransparency(double transparency);

   // LTIImageStage
   virtual lt_uint32 getModifications(const LTIScene &scene) const;

   // for LizardTech internal use only
   lt_int32 getChildXPosAtMag(double mag) const;
   // for LizardTech internal use only
   lt_int32 getChildYPosAtMag(double mag) const;
   // for LizardTech internal use only
   bool getChildScene(const LTIScene &parentScene, LTIScene &childScene) const;


   static LT_STATUS push(LTIImageStage *&pipeline, LTIScene &scene,
                         const LTIPixel *backgroundPixel = nullptr);

protected:
   LT_STATUS decodeBegin(const LTIPixel &pixelProps,
                         const LTIScene &fullScene);
   LT_STATUS decodeStrip(LTISceneBuffer &stripBuffer,
                         const LTIScene &stripScene);
   LT_STATUS decodeEnd(void);

private:
   double m_childXPos_P;
   double m_childYPos_P;

   LTIScene m_parentScene;
   LTIScene m_childScene;
   bool m_haveAnything;
   lt_int32 m_firstStrip;
   lt_int32 m_lastStrip;

   bool m_fillingBackground;
   LTIPixelFillMethod m_fillMethod;
   double m_fuzzyThreshold;
   AlphaMode m_alphaMode;
   float m_transparency;

   LTIPixel *m_decodePixelProps;
};


LT_END_LIZARDTECH_NAMESPACE

#endif // LTI_EMBEDDED_IMAGE_H
